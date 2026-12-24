//! Сбор и отправка обезличенных диагностических отчётов о производительности и вылетах.
//!
//! Отправляет компактный `.tar.gz` (до ~2 МБ) на `https://alegacy.online/launcher-reports/v1/reports`
//! только с согласия игрока (автоматически после закрытия игры или вручную по кнопке).
//! Из логов вырезаются имя пользователя в путях, пароли `--pw`, токены и IP-адреса.

use flate2::{write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::Path,
    time::Duration,
};
use sysinfo::{MemoryRefreshKind, RefreshKind, System};
use tar::{Builder, Header};

pub const DEFAULT_ENDPOINT: &str = "https://alegacy.online/launcher-reports/v1/reports";
const USER_AGENT: &str = "AlegacyLauncher";
const MAX_BUNDLE_BYTES: usize = 1_900_000;

#[derive(Clone, Debug)]
pub struct ReportInput<'a> {
    pub server_id: &'a str,
    pub reason: &'a str,
    pub launcher_version: &'a str,
    pub game_version: Option<&'a str>,
    pub use_optimum: bool,
    pub dotnet_perf: bool,
    pub session_duration_sec: Option<u64>,
    pub exit_success: Option<bool>,
    pub note: Option<&'a str>,
    pub profile_dir: &'a Path,
    pub user_mods_dir: &'a Path,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportMeta {
    server_id: String,
    reason: String,
    launcher_version: String,
    game_version: String,
    use_optimum: bool,
    dotnet_perf: bool,
    os: String,
    ram_gb: u64,
    gpu: String,
    session_duration_sec: Option<u64>,
    exit_success: Option<bool>,
    note: String,
    user_mods: Vec<String>,
}

#[derive(Deserialize)]
struct IngestResponse {
    id: Option<String>,
}

/// Убирает из текста пути с именем пользователя, аргументы `--pw`, IPv4-адреса и строки с токенами.
pub fn sanitize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("sessionkey") || lower.contains("authorization:") || lower.contains("x-server-password") {
            out.push_str("[redacted-secret-line]\n");
            continue;
        }
        let cleaned = redact_ipv4(&redact_user_paths(&redact_pw_flag(line)));
        out.push_str(&cleaned);
        out.push('\n');
    }
    out
}

fn redact_pw_flag(line: &str) -> String {
    let mut result = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(idx) = rest.find("--pw") {
        result.push_str(&rest[..idx]);
        let after = &rest[idx + 4..];
        if let Some(eq_rest) = after.strip_prefix('=') {
            result.push_str("--pw=[redacted]");
            let end = eq_rest.find(char::is_whitespace).unwrap_or(eq_rest.len());
            rest = &eq_rest[end..];
        } else if after.starts_with(char::is_whitespace) {
            result.push_str("--pw [redacted]");
            let trimmed = after.trim_start();
            let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
            rest = &trimmed[end..];
        } else {
            result.push_str("--pw");
            rest = after;
        }
    }
    result.push_str(rest);
    result
}

fn redact_user_paths(line: &str) -> String {
    let mut s = line.to_owned();
    for prefix in ["/home/", "/Users/"] {
        s = replace_path_segment_after(&s, prefix, "~");
    }
    for prefix in ["C:\\Users\\", "c:\\Users\\", "C:/Users/", "c:/Users/"] {
        s = replace_path_segment_after(&s, prefix, "~");
    }
    s
}

fn replace_path_segment_after(input: &str, prefix: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find(prefix) {
        out.push_str(&rest[..idx]);
        out.push_str(replacement);
        let after = &rest[idx + prefix.len()..];
        let seg_end = after
            .find(|c: char| matches!(c, '/' | '\\' | ' ' | '\t' | '"' | '\'' | ',' | ';' | ')' | ']'))
            .unwrap_or(after.len());
        rest = &after[seg_end..];
    }
    out.push_str(rest);
    out
}

fn redact_ipv4(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some(end) = match_ipv4_at(bytes, i) {
                let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
                if after_ok {
                    out.push_str("[ip]");
                    i = end;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn match_ipv4_at(bytes: &[u8], start: usize) -> Option<usize> {
    let mut idx = start;
    for part in 0..4 {
        let mut val: u16 = 0;
        let mut digits = 0;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() && digits < 3 {
            val = val * 10 + (bytes[idx] - b'0') as u16;
            idx += 1;
            digits += 1;
        }
        if digits == 0 || val > 255 {
            return None;
        }
        if part < 3 {
            if idx >= bytes.len() || bytes[idx] != b'.' {
                return None;
            }
            idx += 1;
        }
    }
    // Не трогаем версии вида 1.22.7.0, перед которыми стоит буква v или точка
    if start > 0 && matches!(bytes[start - 1], b'v' | b'V' | b'.') {
        return None;
    }
    Some(idx)
}

/// Извлекает название GPU из `client-main.log` и компактную выжимку (начало + ошибки + хвост).
pub fn extract_client_main_excerpt(raw: &str) -> (Option<String>, String) {
    let lines: Vec<&str> = raw.lines().collect();
    let gpu = lines.iter().find_map(|line| {
        line.split_once("Graphics Card Renderer:")
            .map(|(_, r)| r.trim().to_owned())
            .filter(|s| !s.is_empty())
    });

    if lines.len() <= 350 {
        return (gpu, sanitize_text(&truncate_tail_utf8(raw, 256 * 1024)));
    }

    let head_end = 60.min(lines.len());
    let tail_start = lines.len().saturating_sub(250);
    let mut buf = String::with_capacity(64 * 1024);
    for l in &lines[..head_end] {
        buf.push_str(l);
        buf.push('\n');
    }
    let mut errors = Vec::new();
    for (idx, l) in lines[head_end..tail_start].iter().enumerate() {
        if l.contains("[Error]") || l.contains("[Fatal]") || l.contains("Exception") {
            errors.push((head_end + idx + 1, *l));
            if errors.len() >= 150 {
                break;
            }
        }
    }
    if !errors.is_empty() {
        buf.push_str("\n--- [errors/exceptions excerpt] ---\n");
        for (line_no, l) in errors {
            buf.push_str(&format!("L{line_no}: {l}\n"));
        }
    }
    buf.push_str("\n--- [tail] ---\n");
    for l in &lines[tail_start..] {
        buf.push_str(l);
        buf.push('\n');
    }
    (gpu, sanitize_text(&truncate_tail_utf8(&buf, 256 * 1024)))
}

fn truncate_tail_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut start = s.len() - max_bytes;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    format!("...[truncated]\n{}", &s[start..])
}

fn read_sanitized_tail(path: &Path, max_bytes: usize) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let trimmed = truncate_tail_utf8(&text, max_bytes);
    let clean = sanitize_text(&trimmed);
    if clean.trim().is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn collect_user_mods(user_mods_dir: &Path, server_id: &str) -> Vec<String> {
    let mut list = Vec::new();
    for scope in ["all", server_id] {
        if let Ok(entries) = fs::read_dir(user_mods_dir.join(scope)) {
            for entry in entries.flatten() {
                if entry.path().is_file() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !name.starts_with('.') {
                        list.push(format!("{scope}/{name}"));
                    }
                }
            }
        }
    }
    list.sort();
    list.truncate(40);
    list
}

fn append_tar_bytes<W: Write>(tar: &mut Builder<W>, name: &str, data: &[u8]) -> Result<(), String> {
    let mut header = Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, name, data)
        .map_err(|e| format!("Не удалось упаковать {name}: {e}"))
}

pub fn build_bundle(input: &ReportInput<'_>) -> Result<Vec<u8>, String> {
    let logs_dir = input.profile_dir.join("Logs");
    let main_raw = fs::read(logs_dir.join("client-main.log"))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    let (gpu, main_excerpt) = match main_raw.as_deref() {
        Some(raw) => {
            let (g, ex) = extract_client_main_excerpt(raw);
            (g, Some(ex))
        }
        None => (None, None),
    };

    let mut sys = System::new_with_specifics(RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()));
    sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
    let ram_gb = sys.total_memory() / (1024 * 1024 * 1024);

    let note = input
        .note
        .map(|s| sanitize_text(s.trim()).trim().chars().take(400).collect::<String>())
        .unwrap_or_default();

    let meta = ReportMeta {
        server_id: input.server_id.to_owned(),
        reason: input.reason.to_owned(),
        launcher_version: input.launcher_version.to_owned(),
        game_version: input.game_version.unwrap_or("").to_owned(),
        use_optimum: input.use_optimum,
        dotnet_perf: input.dotnet_perf,
        os: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        ram_gb,
        gpu: gpu.unwrap_or_default(),
        session_duration_sec: input.session_duration_sec,
        exit_success: input.exit_success,
        note,
        user_mods: collect_user_mods(input.user_mods_dir, input.server_id),
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;

    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    {
        let mut tar = Builder::new(&mut gz);
        append_tar_bytes(&mut tar, "meta.json", &meta_bytes)?;

        if let Some(excerpt) = main_excerpt {
            if !excerpt.trim().is_empty() {
                append_tar_bytes(&mut tar, "client-main-excerpt.log", excerpt.as_bytes())?;
            }
        }
        for (name, cap) in [
            ("alegacy-perf.log", 512 * 1024),
            ("alegacy-fps.log", 256 * 1024),
            ("alegacy-fps-summary.txt", 128 * 1024),
            ("client-crash.log", 128 * 1024),
            ("launcher-game-output.log", 64 * 1024),
        ] {
            if let Some(content) = read_sanitized_tail(&logs_dir.join(name), cap) {
                append_tar_bytes(&mut tar, name, content.as_bytes())?;
            }
        }
        tar.finish().map_err(|e| format!("Ошибка сборки архива отчёта: {e}"))?;
    }
    let archive = gz.finish().map_err(|e| format!("Ошибка сжатия отчёта: {e}"))?;
    if archive.len() > MAX_BUNDLE_BYTES {
        return Err("Архив отчёта превысил допустимый размер".into());
    }
    Ok(archive)
}

pub fn send(input: &ReportInput<'_>) -> Result<String, String> {
    let bundle = build_bundle(input)?;
    send_bundle(DEFAULT_ENDPOINT, &bundle)
}

pub fn send_bundle(endpoint: &str, bundle: &[u8]) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(25))
        .user_agent(USER_AGENT)
        .build();
    let resp = agent
        .post(endpoint)
        .set("X-Launcher-Report", "1")
        .set("Content-Type", "application/gzip")
        .send_bytes(bundle)
        .map_err(|e| format!("Не удалось отправить отчёт: {e}"))?;
    let parsed: IngestResponse = serde_json::from_reader(resp.into_reader()).unwrap_or(IngestResponse { id: None });
    Ok(parsed.id.unwrap_or_else(|| "ok".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use tar::Archive;
    use tempfile::tempdir;

    #[test]
    fn sanitizes_paths_passwords_tokens_and_ips() {
        let raw = "\
Process path: /home/nikita/.local/share/Alegacy/optimum/runtime/Vintagestory
Windows: C:\\Users\\Alice\\AppData\\Roaming\\Vintagestory
Cmd: --connect 45.131.66.151 --pw SuperSecret123 --dataPath /home/nikita/data
Alt: --pw=AnotherSecret
UDP: connected on local endpoint: 10.107.214.135:41494
Game Version: v1.22.7.0
Authorization: Bearer secret-token
";
        let clean = sanitize_text(raw);
        assert!(!clean.contains("nikita"));
        assert!(!clean.contains("Alice"));
        assert!(!clean.contains("SuperSecret123"));
        assert!(!clean.contains("AnotherSecret"));
        assert!(!clean.contains("45.131.66.151"));
        assert!(!clean.contains("10.107.214.135"));
        assert!(!clean.contains("secret-token"));
        assert!(clean.contains("~/.local/share/Alegacy"));
        assert!(clean.contains("~\\AppData\\Roaming"));
        assert!(clean.contains("--pw [redacted]"));
        assert!(clean.contains("--pw=[redacted]"));
        assert!(clean.contains("[ip]:41494"));
        assert!(clean.contains("v1.22.7.0"));
    }

    #[test]
    fn builds_valid_sanitized_tar_gz_bundle() {
        let dir = tempdir().unwrap();
        let profile = dir.path().join("profile");
        let logs = profile.join("Logs");
        let user_mods = dir.path().join("user-mods");
        fs::create_dir_all(&logs).unwrap();
        fs::create_dir_all(user_mods.join("all")).unwrap();
        fs::write(user_mods.join("all/YantarelShaders.zip"), b"zip").unwrap();
        fs::write(
            logs.join("client-main.log"),
            "Game Version: v1.22.7 + Optimum v0.4.11\nGraphics Card Renderer: NVIDIA GeForce GTX 1650\nPath: /home/testuser/game\n",
        )
        .unwrap();
        fs::write(logs.join("alegacy-perf.log"), "fps=105 HITCH 42.3ms\n").unwrap();

        let bundle = build_bundle(&ReportInput {
            server_id: "creative",
            reason: "auto",
            launcher_version: "0.3.2",
            game_version: Some("1.22.7"),
            use_optimum: true,
            dotnet_perf: true,
            session_duration_sec: Some(120),
            exit_success: Some(true),
            note: Some("тестовый коммент"),
            profile_dir: &profile,
            user_mods_dir: &user_mods,
        })
        .unwrap();

        assert_eq!(&bundle[..2], b"\x1f\x8b");
        let mut archive = Archive::new(GzDecoder::new(bundle.as_slice()));
        let mut names = Vec::new();
        let mut meta_text = String::new();
        let mut excerpt_text = String::new();
        for entry in archive.entries().unwrap() {
            let mut e = entry.unwrap();
            let name = e.path().unwrap().to_string_lossy().into_owned();
            if name == "meta.json" {
                std::io::Read::read_to_string(&mut e, &mut meta_text).unwrap();
            } else if name == "client-main-excerpt.log" {
                std::io::Read::read_to_string(&mut e, &mut excerpt_text).unwrap();
            }
            names.push(name);
        }
        assert!(names.contains(&"meta.json".to_string()));
        assert!(names.contains(&"alegacy-perf.log".to_string()));
        assert!(names.contains(&"client-main-excerpt.log".to_string()));
        assert!(meta_text.contains("NVIDIA GeForce GTX 1650"));
        assert!(meta_text.contains("all/YantarelShaders.zip"));
        assert!(!excerpt_text.contains("testuser"));
    }
}
