//! Интеграция клиентского оверлея Optimum (https://github.com/StratumServer/Optimum).
//!
//! Оверлей (~10 МБ) не содержит проприетарных файлов Vintage Story и никогда не изменяет
//! исходную папку игры пользователя: лаунчер собирает изолированную shadow-папку в
//! `<launcher_dir>/optimum/runtime/` (симлинки/хардлинки на оригинальную игру + оверлей поверх),
//! проверяя SHA-256 архива по официальному `optimum-manifest-<rid>.json`.

use flate2::read::GzDecoder;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant, UNIX_EPOCH},
};
use tar::Archive;

use crate::{game, profile};

const MIRROR_INDEX_URL: &str = "https://alegacy.online/launcher/optimum/index.json";
const RELEASES_API: &str = "https://api.github.com/repos/StratumServer/Optimum/releases?per_page=15";
const USER_AGENT: &str = "AlegacyLauncher";
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledState {
    pub optimum_version: String,
    pub game_version: String,
    pub game_dir: String,
    pub lib_size: u64,
    pub lib_mtime_secs: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimumStatus {
    pub supported_platform: bool,
    pub is_official_build: bool,
    pub game_version: Option<String>,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub enabled: bool,
    pub needs_reinstall: bool,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub unsupported_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestArchive {
    pub filename: String,
    #[serde(default)]
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimumManifest {
    pub optimum_version: String,
    #[serde(default)]
    pub supported_game_versions: Vec<String>,
    pub archive: ManifestArchive,
}

#[derive(Clone, Debug)]
pub struct ResolvedRelease {
    pub manifest: OptimumManifest,
    pub archive_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MirrorIndex {
    #[serde(default)]
    entries: Vec<MirrorEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MirrorEntry {
    rid: String,
    manifest: OptimumManifest,
    archive_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

type ReleaseCache = HashMap<String, (Instant, Option<ResolvedRelease>)>;
static RELEASE_CACHE: Mutex<Option<ReleaseCache>> = Mutex::new(None);

pub fn supported_platform() -> bool {
    cfg!(all(target_arch = "x86_64", any(target_os = "linux", target_os = "windows")))
}

pub fn rid() -> &'static str {
    if cfg!(windows) {
        "win-x64"
    } else {
        "linux-x64"
    }
}

pub fn runtime_dir(optimum_dir: &Path) -> PathBuf {
    optimum_dir.join("runtime")
}

fn state_path(optimum_dir: &Path) -> PathBuf {
    optimum_dir.join("state.json")
}

pub fn read_state(optimum_dir: &Path) -> Option<InstalledState> {
    let bytes = fs::read(state_path(optimum_dir)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn lib_fingerprint(game_dir: &Path) -> Option<(u64, u64)> {
    let meta = fs::metadata(game_dir.join("VintagestoryLib.dll")).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((meta.len(), mtime))
}

pub fn state_matches_game(state: &InstalledState, game_dir: &Path, game_version: Option<&str>) -> bool {
    if state.game_dir != game_dir.to_string_lossy() {
        return false;
    }
    if let Some(ver) = game_version {
        if state.game_version != ver {
            return false;
        }
    }
    match lib_fingerprint(game_dir) {
        Some((size, mtime)) => state.lib_size == size && state.lib_mtime_secs == mtime,
        None => false,
    }
}

fn is_runtime_ready(rt: &Path) -> bool {
    rt.join(game::EXECUTABLE).is_file() && rt.join(".optimum").join("manifest.json").is_file()
}

/// Возвращает `(runtime_dir, executable_path)`, если Optimum установлен и соответствует текущей папке/версии игры.
pub fn runtime_executable(optimum_dir: &Path, game_dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    if !supported_platform() {
        return Err("Optimum поддерживается только на Windows x64 и Linux x64".into());
    }
    if profile::settings_file(game_dir) != profile::OFFICIAL_SETTINGS {
        return Err("Optimum работает только с официальным клиентом Vintage Story".into());
    }
    let state = read_state(optimum_dir).ok_or("Optimum не установлен — установите его во вкладке «Моды → Дополнения»")?;
    let game_ver = game::detect_version_fast(game_dir);
    if !state_matches_game(&state, game_dir, game_ver.as_deref()) {
        return Err("Игра обновилась или изменилась папка — переустановите Optimum во вкладке «Моды → Дополнения»".into());
    }
    let rt = runtime_dir(optimum_dir);
    if !is_runtime_ready(&rt) {
        return Err("Файлы Optimum повреждены или устарели — переустановите его во вкладке «Моды → Дополнения»".into());
    }
    Ok((rt.clone(), rt.join(game::EXECUTABLE)))
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
}

fn find_in_mirror_index(index: &MirrorIndex, target_rid: &str, game_version: &str) -> Option<ResolvedRelease> {
    index
        .entries
        .iter()
        .find(|e| {
            e.rid.eq_ignore_ascii_case(target_rid)
                && e.manifest.supported_game_versions.iter().any(|v| v == game_version)
        })
        .map(|e| ResolvedRelease {
            manifest: e.manifest.clone(),
            archive_url: e.archive_url.clone(),
        })
}

fn find_release_via_mirror(agent: &ureq::Agent, game_version: &str) -> Result<Option<ResolvedRelease>, String> {
    let resp = agent
        .get(MIRROR_INDEX_URL)
        .call()
        .map_err(|e| format!("Не удалось загрузить зеркало Optimum: {e}"))?;
    let index: MirrorIndex = serde_json::from_reader(resp.into_reader())
        .map_err(|e| format!("Некорректный ответ зеркала Optimum: {e}"))?;
    Ok(find_in_mirror_index(&index, rid(), game_version))
}

fn find_release_via_github(agent: &ureq::Agent, game_version: &str) -> Result<Option<ResolvedRelease>, String> {
    let resp = agent
        .get(RELEASES_API)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Не удалось получить список релизов Optimum: {e}"))?;
    let releases: Vec<GhRelease> = serde_json::from_reader(resp.into_reader())
        .map_err(|e| format!("Некорректный ответ GitHub API: {e}"))?;

    let manifest_name = format!("optimum-manifest-{}.json", rid());
    for rel in releases.into_iter().filter(|r| !r.draft && !r.prerelease) {
        let Some(manifest_asset) = rel.assets.iter().find(|a| a.name == manifest_name) else {
            continue;
        };
        let Ok(resp) = agent.get(&manifest_asset.browser_download_url).call() else {
            continue;
        };
        let Ok(manifest) = serde_json::from_reader::<_, OptimumManifest>(resp.into_reader()) else {
            continue;
        };
        if manifest.supported_game_versions.iter().any(|v| v == game_version) {
            let Some(archive_asset) = rel.assets.iter().find(|a| a.name == manifest.archive.filename) else {
                continue;
            };
            return Ok(Some(ResolvedRelease {
                manifest,
                archive_url: archive_asset.browser_download_url.clone(),
            }));
        }
    }
    Ok(None)
}

/// Находит последний релиз Optimum для `game_version`: сначала через зеркало на `alegacy.online`,
/// а при его недоступности (или отсутствии нужной версии) — через официальный GitHub Releases API.
pub fn find_release_for_version(game_version: &str, force_refresh: bool) -> Result<Option<ResolvedRelease>, String> {
    if !supported_platform() {
        return Ok(None);
    }
    let cache_key = format!("{}:{game_version}", rid());
    if !force_refresh {
        let guard = RELEASE_CACHE.lock().unwrap();
        if let Some(map) = guard.as_ref() {
            if let Some((at, cached)) = map.get(&cache_key) {
                if at.elapsed() < CACHE_TTL {
                    return Ok(cached.clone());
                }
            }
        }
    }

    let agent = http_agent();
    let found = match find_release_via_mirror(&agent, game_version) {
        Ok(Some(rel)) => Some(rel),
        Ok(None) => match find_release_via_github(&agent, game_version) {
            Ok(rel) => rel,
            Err(_) => None,
        },
        Err(mirror_err) => find_release_via_github(&agent, game_version)
            .map_err(|gh_err| format!("{mirror_err}; {gh_err}"))?,
    };

    let mut guard = RELEASE_CACHE.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(cache_key, (Instant::now(), found.clone()));
    Ok(found)
}

pub fn status(optimum_dir: &Path, game_dir: Option<&Path>, enabled: bool, check_remote: bool) -> OptimumStatus {
    let supported = supported_platform();
    let is_official = game_dir.is_some_and(|dir| profile::settings_file(dir) == profile::OFFICIAL_SETTINGS);
    let game_version = game_dir.and_then(game::detect_version_fast);
    let state = read_state(optimum_dir);
    let exe_ok = is_runtime_ready(&runtime_dir(optimum_dir));
    let installed = state.is_some() && exe_ok;
    let installed_version = state.as_ref().filter(|_| exe_ok).map(|s| s.optimum_version.clone());
    let needs_reinstall = match (&state, game_dir) {
        (Some(st), Some(dir)) if exe_ok => !state_matches_game(st, dir, game_version.as_deref()),
        _ => false,
    };

    let mut unsupported_reason = None;
    if !supported {
        unsupported_reason = Some("Доступно только для Windows x64 и Linux x64".into());
    } else if game_dir.is_none() {
        unsupported_reason = Some("Сначала укажите папку с Vintage Story в настройках".into());
    } else if !is_official {
        unsupported_reason = Some("Работает только с официальным клиентом Vintage Story (не fplay)".into());
    } else if game_version.is_none() {
        unsupported_reason = Some("Не удалось определить версию установленной Vintage Story".into());
    }

    let mut latest_version = None;
    let mut update_available = false;
    if check_remote && unsupported_reason.is_none() {
        if let Some(ver) = game_version.as_deref() {
            if let Ok(Some(rel)) = find_release_for_version(ver, false) {
                latest_version = Some(rel.manifest.optimum_version.clone());
                if let Some(cur) = installed_version.as_deref() {
                    update_available = match (Version::parse(cur), Version::parse(&rel.manifest.optimum_version)) {
                        (Ok(old), Ok(new)) => old.cmp_precedence(&new).is_lt(),
                        _ => cur != rel.manifest.optimum_version,
                    };
                }
            } else if let Ok(None) = find_release_for_version(ver, false) {
                if !installed {
                    unsupported_reason = Some(format!("Нет сборки Optimum для Vintage Story {ver}"));
                }
            }
        }
    }

    OptimumStatus {
        supported_platform: supported,
        is_official_build: is_official,
        game_version,
        installed,
        installed_version,
        enabled: enabled && installed && !needs_reinstall,
        needs_reinstall,
        latest_version,
        update_available,
        unsupported_reason,
    }
}

pub fn install(
    optimum_dir: &Path,
    game_dir: &Path,
    mut emit: impl FnMut(Progress),
) -> Result<InstalledState, String> {
    if !supported_platform() {
        return Err("Optimum поддерживается только на Windows x64 и Linux x64".into());
    }
    if !game::is_game_dir(game_dir) {
        return Err("Указанная папка не содержит Vintage Story".into());
    }
    if profile::settings_file(game_dir) != profile::OFFICIAL_SETTINGS {
        return Err("Optimum работает только с официальным клиентом Vintage Story".into());
    }
    let game_version = game::detect_version_fast(game_dir)
        .ok_or("Не удалось определить версию Vintage Story")?;

    emit(Progress {
        phase: "lookup",
        done: 0,
        total: 0,
        text: format!("Ищем Optimum для Vintage Story {game_version}…"),
    });

    let release = find_release_for_version(&game_version, true)?
        .ok_or_else(|| format!("Для Vintage Story {game_version} не найден совместимый релиз Optimum"))?;

    let expected_size = release.manifest.archive.size;
    emit(Progress {
        phase: "download",
        done: 0,
        total: expected_size,
        text: format!("Скачиваем Optimum v{}…", release.manifest.optimum_version),
    });

    let agent = http_agent();
    let resp = agent
        .get(&release.archive_url)
        .call()
        .map_err(|e| format!("Не удалось скачать оверлей Optimum: {e}"))?;
    let total = resp
        .header("content-length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(expected_size);

    let mut reader = resp.into_reader();
    let mut archive_bytes = Vec::with_capacity(total.min(64 * 1024 * 1024) as usize);
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;
    let mut last_emit = Instant::now();
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Ошибка загрузки оверлея Optimum: {e}"))?;
        if n == 0 {
            break;
        }
        archive_bytes.extend_from_slice(&buf[..n]);
        done += n as u64;
        if last_emit.elapsed().as_millis() >= 100 || (total > 0 && done >= total) {
            last_emit = Instant::now();
            emit(Progress {
                phase: "download",
                done,
                total,
                text: format!("Скачиваем Optimum v{}…", release.manifest.optimum_version),
            });
        }
    }

    emit(Progress {
        phase: "verify",
        done: 0,
        total: 0,
        text: "Проверяем подпись SHA-256 и готовим изолированную папку…".into(),
    });

    stage_runtime_with_patcher(
        optimum_dir,
        game_dir,
        &game_version,
        &release.manifest,
        &archive_bytes,
        |staging, overlay_dir| {
            emit(Progress {
                phase: "patch",
                done: 0,
                total: 0,
                text: format!("Применяем патчи Optimum v{}…", release.manifest.optimum_version),
            });
            run_optimum_patcher(staging, overlay_dir)
        },
    )
}

pub fn verify_sha256(bytes: &[u8], expected_raw: &str) -> Result<(), String> {
    let expected = expected_raw
        .trim()
        .strip_prefix("sha256:")
        .unwrap_or(expected_raw.trim());
    let actual = format!("{:x}", Sha256::digest(bytes));
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(format!(
            "Контрольная сумма архива Optimum не совпала (ожидалась {expected}, получена {actual})"
        ));
    }
    Ok(())
}

/// Собирает изолированную shadow-папку `<optimum_dir>/runtime/` и прогоняет по ней
/// официальный CLI `optimum patch --game-dir <staging> --overlay <overlay> --no-backup`,
/// не изменяя ни одного байта в исходной `game_dir`.
fn stage_runtime_with_patcher(
    optimum_dir: &Path,
    game_dir: &Path,
    game_version: &str,
    manifest: &OptimumManifest,
    overlay_tar_gz: &[u8],
    run_patcher: impl FnOnce(&Path, &Path) -> Result<(), String>,
) -> Result<InstalledState, String> {
    verify_sha256(overlay_tar_gz, &manifest.archive.sha256)?;

    let (lib_size, lib_mtime_secs) = lib_fingerprint(game_dir)
        .ok_or("Не найден VintagestoryLib.dll в папке игры")?;

    fs::create_dir_all(optimum_dir).map_err(|e| e.to_string())?;
    let staging = optimum_dir.join("runtime.staging");
    let overlay_dir = optimum_dir.join("overlay.staging");
    let target = runtime_dir(optimum_dir);
    let backup = optimum_dir.join("runtime.old");

    for dir in [&staging, &overlay_dir, &backup] {
        if dir.exists() || fs::symlink_metadata(dir).is_ok() {
            let _ = remove_tree(dir);
        }
    }
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    fs::create_dir_all(&overlay_dir).map_err(|e| e.to_string())?;

    let build_res = (|| -> Result<(), String> {
        populate_vanilla_shadow(game_dir, &staging).map_err(|e| format!("Не удалось подготовить файлы игры: {e}"))?;
        extract_overlay(overlay_tar_gz, &overlay_dir)?;
        ensure_overlay_executables(&overlay_dir)?;
        run_patcher(&staging, &overlay_dir)?;
        if !is_runtime_ready(&staging) {
            return Err("После патчинга Optimum не найдены необходимые файлы запуска".into());
        }
        Ok(())
    })();

    let _ = remove_tree(&overlay_dir);

    if let Err(err) = build_res {
        let _ = remove_tree(&staging);
        return Err(err);
    }

    if target.exists() {
        fs::rename(&target, &backup).map_err(|e| format!("Не удалось заменить старую версию Optimum: {e}"))?;
    }
    if let Err(err) = fs::rename(&staging, &target) {
        if backup.exists() {
            let _ = fs::rename(&backup, &target);
        }
        return Err(format!("Не удалось активировать папку Optimum: {err}"));
    }
    if backup.exists() {
        let _ = remove_tree(&backup);
    }

    let state = InstalledState {
        optimum_version: manifest.optimum_version.clone(),
        game_version: game_version.to_owned(),
        game_dir: game_dir.to_string_lossy().into_owned(),
        lib_size,
        lib_mtime_secs,
    };
    let bytes = serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?;
    fs::write(state_path(optimum_dir), bytes).map_err(|e| e.to_string())?;
    Ok(state)
}

/// Преобразует путь в абсолютный и снимает Windows-префикс `\\?\` (который добавляет
/// `fs::canonicalize`): внешние .NET-утилиты вроде `optimum.exe` клеят к `--game-dir`
/// относительные пути с прямым слэшем (`.optimum/manifest.json`), а Win32 запрещает `/`
/// внутри verbatim-путей `\\?\...`.
fn clean_external_path(path: &Path) -> PathBuf {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    strip_windows_verbatim(&resolved)
}

fn strip_windows_verbatim(path: &Path) -> PathBuf {
    if let Some(s) = path.to_str() {
        if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        if let Some(local) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(local);
        }
    }
    path.to_path_buf()
}

fn run_optimum_patcher(staging: &Path, overlay_dir: &Path) -> Result<(), String> {
    let staging_abs = clean_external_path(staging);
    let overlay_abs = clean_external_path(overlay_dir);
    let cli = overlay_abs.join(game::OPTIMUM_EXECUTABLE);

    let mut cmd = Command::new(&cli);
    cmd.args(["patch", "--game-dir"])
        .arg(&staging_abs)
        .arg("--overlay")
        .arg(&overlay_abs)
        .arg("--no-backup")
        .current_dir(&overlay_abs)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("Не удалось запустить патчер Optimum ({}): {e}", cli.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .last()
            .unwrap_or("неизвестная ошибка");
        return Err(format!("Патчер Optimum завершился с ошибкой: {detail}"));
    }
    Ok(())
}

pub fn uninstall(optimum_dir: &Path, profiles_dir: &Path) -> Result<(), String> {
    for name in ["runtime", "runtime.staging", "runtime.old", "overlay.staging"] {
        let p = optimum_dir.join(name);
        if p.exists() || fs::symlink_metadata(&p).is_ok() {
            remove_tree(&p).map_err(|e| format!("Не удалось удалить папку Optimum: {e}"))?;
        }
    }
    let st = state_path(optimum_dir);
    if st.exists() {
        let _ = fs::remove_file(st);
    }
    if let Ok(entries) = fs::read_dir(profiles_dir) {
        for entry in entries.flatten() {
            let cache = entry.path().join(".optimum");
            if cache.is_dir() {
                let _ = fs::remove_dir_all(cache);
            }
        }
    }
    Ok(())
}

const SKIP_VANILLA_ROOT: &[&str] = &[
    ".optimum",
    "patcher",
    "optimum",
    "optimum.exe",
    "optimum.dll",
    "optimum.deps.json",
    "optimum.runtimeconfig.json",
    "CliWrap.dll",
    "Mono.Cecil.dll",
    "Mono.Cecil.Mdb.dll",
    "Mono.Cecil.Pdb.dll",
    "Mono.Cecil.Rocks.dll",
];

fn populate_vanilla_shadow(game_dir: &Path, staging: &Path) -> io::Result<()> {
    for entry in fs::read_dir(game_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if SKIP_VANILLA_ROOT.iter().any(|s| s.eq_ignore_ascii_case(&name_str)) {
            continue;
        }
        let src = entry.path();
        let dst = staging.join(&name);
        let meta = fs::metadata(&src)?;

        if meta.is_dir() {
            if name_str.eq_ignore_ascii_case("assets") {
                populate_assets_shadow(&src, &dst)?;
            } else if name_str.eq_ignore_ascii_case("Mods") {
                populate_mods_shadow(&src, &dst)?;
            } else if name_str.eq_ignore_ascii_case("Lib") {
                populate_lib_shadow(&src, &dst)?;
            } else {
                link_or_copy_dir(&src, &dst)?;
            }
        } else {
            // Все корневые файлы копируем реально:
            // - `Vintagestory(.exe)` не должен быть симлинком, иначе .NET резолвит AppContext.BaseDirectory в `game_dir`
            // - `VintagestoryLib.dll` / `VintagestoryAPI.dll` / `run.sh` модифицируются `optimum patch`
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Линкует всё в `assets/`, кроме `assets/game/shaders/` и `assets/game/lang/` —
/// их копируем реально, т.к. `optimum patch` проверяет `SymlinkComponentCheck`,
/// перезаписывает шейдеры и мержит JSON-локализации.
fn populate_assets_shadow(src_assets: &Path, dst_assets: &Path) -> io::Result<()> {
    fs::create_dir_all(dst_assets)?;
    for entry in fs::read_dir(src_assets)? {
        let entry = entry?;
        let name = entry.file_name();
        let src = entry.path();
        let dst = dst_assets.join(&name);
        if name.to_string_lossy().eq_ignore_ascii_case("game") && src.is_dir() {
            fs::create_dir_all(&dst)?;
            for sub in fs::read_dir(&src)? {
                let sub = sub?;
                let sub_name = sub.file_name();
                let sub_name_str = sub_name.to_string_lossy();
                let sub_src = sub.path();
                let sub_dst = dst.join(&sub_name);
                if (sub_name_str.eq_ignore_ascii_case("shaders") || sub_name_str.eq_ignore_ascii_case("lang"))
                    && sub_src.is_dir()
                {
                    copy_dir_recursive(&sub_src, &sub_dst)?;
                } else if sub_src.is_dir() {
                    link_or_copy_dir(&sub_src, &sub_dst)?;
                } else {
                    link_or_copy_file(&sub_src, &sub_dst)?;
                }
            }
        } else if src.is_dir() {
            link_or_copy_dir(&src, &dst)?;
        } else {
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Делает `Lib/` реальной директорией, копируя `cairo-sharp.*` (его заменяет `optimum patch`),
/// а остальные библиотеки линкуя без копирования.
fn populate_lib_shadow(src_lib: &Path, dst_lib: &Path) -> io::Result<()> {
    fs::create_dir_all(dst_lib)?;
    for entry in fs::read_dir(src_lib)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let src = entry.path();
        let dst = dst_lib.join(&name);
        if src.is_dir() {
            link_or_copy_dir(&src, &dst)?;
        } else if name_str.eq_ignore_ascii_case("cairo-sharp.dll")
            || name_str.eq_ignore_ascii_case("cairo-sharp.pdb")
        {
            fs::copy(&src, &dst)?;
        } else {
            link_or_copy_file(&src, &dst)?;
        }
    }
    Ok(())
}

/// Копирует встроенные моды игры (`VSEssentials.dll`, `VSSurvivalMod.dll` и др.) в `runtime/Mods/`,
/// чтобы `optimum patch` патчил только нашу копию.
fn populate_mods_shadow(src_mods: &Path, dst_mods: &Path) -> io::Result<()> {
    fs::create_dir_all(dst_mods)?;
    for entry in fs::read_dir(src_mods)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.eq_ignore_ascii_case("optimum") {
            continue;
        }
        let src = entry.path();
        let dst = dst_mods.join(&name);
        if src.is_dir() {
            link_or_copy_dir(&src, &dst)?;
        } else {
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn detect_wrapper_prefix(overlay_tar_gz: &[u8]) -> Result<Option<PathBuf>, String> {
    const KNOWN_ROOT_DIRS: &[&str] = &["assets", "Mods", "patcher", ".optimum", "Lib"];
    let gz = GzDecoder::new(overlay_tar_gz);
    let mut archive = Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| format!("Не удалось открыть архив оверлея Optimum: {e}"))?;

    let mut common: Option<PathBuf> = None;
    let mut saw_nested = false;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Ошибка чтения записи оверлея Optimum: {e}"))?;
        let rel = entry
            .path()
            .map_err(|e| format!("Некорректный путь в архиве Optimum: {e}"))?
            .into_owned();
        let mut comps = rel.components().filter(|c| !matches!(c, Component::CurDir));
        let Some(first) = comps.next() else { continue };
        let Component::Normal(first_os) = first else { return Ok(None) };
        if comps.next().is_some() {
            saw_nested = true;
        }
        let first_path = PathBuf::from(first_os);
        match &common {
            None => common = Some(first_path),
            Some(prev) if *prev == first_path => {}
            Some(_) => return Ok(None),
        }
    }

    if !saw_nested {
        return Ok(None);
    }
    if let Some(prefix) = common {
        let name = prefix.to_string_lossy();
        if KNOWN_ROOT_DIRS.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
            return Ok(None);
        }
        return Ok(Some(prefix));
    }
    Ok(None)
}

/// Если на пути к записываемому файлу оверлея встречается симлинк/junction на папку внутри
/// исходной установки Vintage Story (например `assets/game/lang`), разворачиваем эту ссылку
/// в реальную папку с линками на её содержимое, чтобы запись никогда не коснулась `game_dir`.
fn materialize_parent_chain(staging: &Path, rel_dir: &Path) -> io::Result<()> {
    let mut cur = staging.to_path_buf();
    for comp in rel_dir.components() {
        let Component::Normal(part) = comp else { continue };
        cur.push(part);
        let Ok(meta) = fs::symlink_metadata(&cur) else {
            fs::create_dir_all(&cur)?;
            continue;
        };
        if meta.file_type().is_symlink() || fs::read_link(&cur).is_ok() {
            let orig = fs::read_link(&cur)?;
            let orig_abs = if orig.is_absolute() {
                orig
            } else {
                cur.parent().unwrap_or(staging).join(orig)
            };
            #[cfg(windows)]
            let _ = fs::remove_dir(&cur).or_else(|_| fs::remove_file(&cur));
            #[cfg(not(windows))]
            fs::remove_file(&cur)?;

            fs::create_dir_all(&cur)?;
            if orig_abs.is_dir() {
                for entry in fs::read_dir(&orig_abs)? {
                    let entry = entry?;
                    let src = entry.path();
                    let dst = cur.join(entry.file_name());
                    if src.is_dir() {
                        link_or_copy_dir(&src, &dst)?;
                    } else {
                        link_or_copy_file(&src, &dst)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn extract_overlay(overlay_tar_gz: &[u8], staging: &Path) -> Result<(), String> {
    let strip_prefix = detect_wrapper_prefix(overlay_tar_gz)?;
    let gz = GzDecoder::new(overlay_tar_gz);
    let mut archive = Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| format!("Не удалось открыть архив оверлея Optimum: {e}"))?;

    for entry in entries {
        let mut entry = entry.map_err(|e| format!("Ошибка чтения записи оверлея Optimum: {e}"))?;
        let raw_rel = entry
            .path()
            .map_err(|e| format!("Некорректный путь в архиве Optimum: {e}"))?
            .into_owned();

        // Защита от path traversal
        if raw_rel.is_absolute()
            || raw_rel.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(format!("Небезопасный путь в архиве Optimum: {}", raw_rel.display()));
        }

        let cleaned: PathBuf = raw_rel
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .collect();
        let rel = match &strip_prefix {
            Some(prefix) => match cleaned.strip_prefix(prefix) {
                Ok(rest) if !rest.as_os_str().is_empty() => rest.to_path_buf(),
                _ => continue,
            },
            None => cleaned,
        };
        if rel.as_os_str().is_empty() {
            continue;
        }

        let target = staging.join(&rel);
        let etype = entry.header().entry_type();
        if etype.is_dir() {
            materialize_parent_chain(staging, &rel).map_err(|e| e.to_string())?;
        } else if etype.is_file() {
            if let Some(rel_parent) = rel.parent() {
                materialize_parent_chain(staging, rel_parent).map_err(|e| e.to_string())?;
            }
            // Если там раньше был симлинк/хардлинк на файл игры — удаляем его перед записью,
            // чтобы гарантированно НЕ переписать файл внутри исходной папки игры!
            if fs::symlink_metadata(&target).is_ok() {
                let _ = fs::remove_file(&target);
            }
            let mut out = fs::File::create(&target).map_err(|e| e.to_string())?;
            io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            out.flush().map_err(|e| e.to_string())?;
            #[cfg(unix)]
            if let Ok(mode) = entry.header().mode() {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode));
            }
        }
    }
    Ok(())
}

fn ensure_overlay_executables(overlay_dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for rel in ["optimum", "patcher/Optimum.Patcher"] {
            let p = overlay_dir.join(rel);
            if p.is_file() {
                fs::set_permissions(&p, fs::Permissions::from_mode(0o755))
                    .map_err(|e| format!("Не удалось выдать права на запуск {rel}: {e}"))?;
            }
        }
    }
    if !overlay_dir.join(game::OPTIMUM_EXECUTABLE).is_file() {
        return Err(format!("В оверлее Optimum не найден исполняемый файл {}", game::OPTIMUM_EXECUTABLE));
    }
    Ok(())
}

fn link_or_copy_file(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
    }
    #[cfg(windows)]
    {
        fs::hard_link(src, dst).or_else(|_| fs::copy(src, dst).map(|_| ()))
    }
}

fn link_or_copy_dir(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ok = Command::new("cmd")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/C", "mklink", "/J"])
            .arg(dst)
            .arg(src)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            Ok(())
        } else {
            copy_dir_recursive(src, dst)
        }
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let s = entry.path();
        let d = dst.join(entry.file_name());
        if s.is_dir() {
            copy_dir_recursive(&s, &d)?;
        } else {
            fs::copy(&s, &d)?;
        }
    }
    Ok(())
}

/// Безопасное удаление shadow-папки: симлинки и junction-точки удаляются как ссылки,
/// не заходя внутрь оригинальной папки Vintage Story.
fn remove_tree(path: &Path) -> io::Result<()> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() || fs::read_link(path).is_ok() {
        #[cfg(windows)]
        {
            return fs::remove_dir(path).or_else(|_| fs::remove_file(path));
        }
        #[cfg(not(windows))]
        {
            return fs::remove_file(path);
        }
    }
    if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            remove_tree(&entry.path())?;
        }
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use tar::Builder;
    use tempfile::tempdir;

    fn make_tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut tar = Builder::new(&mut enc);
            for (path, data) in files {
                let mut header = tar::Header::new_gnu();
                header.set_size(data.len() as u64);
                header.set_mode(0o755);
                header.set_cksum();
                tar.append_data(&mut header, *path, *data).unwrap();
            }
            tar.finish().unwrap();
        }
        enc.finish().unwrap()
    }

    fn setup_mock_game(dir: &Path) {
        fs::create_dir_all(dir.join("Lib")).unwrap();
        fs::create_dir_all(dir.join("Mods")).unwrap();
        fs::create_dir_all(dir.join("assets/game/shaders")).unwrap();
        fs::create_dir_all(dir.join("assets/game/lang")).unwrap();
        fs::create_dir_all(dir.join("assets/survival")).unwrap();
        fs::write(dir.join(game::EXECUTABLE), b"vanilla-exe").unwrap();
        fs::write(dir.join("VintagestoryAPI.dll"), b"api-dll").unwrap();
        fs::write(dir.join("VintagestoryLib.dll"), b"lib-dll-v1").unwrap();
        fs::write(dir.join("Lib/openal.so"), b"openal").unwrap();
        fs::write(dir.join("Lib/cairo-sharp.dll"), b"vanilla-cairo").unwrap();
        fs::write(dir.join("Mods/VSEssentials.dll"), b"essentials").unwrap();
        fs::write(dir.join("Mods/VSSurvivalMod.dll"), b"survival").unwrap();
        fs::write(dir.join("assets/version-1.22.7.txt"), b"").unwrap();
        fs::write(dir.join("assets/game/shaders/chunkopaque.fsh"), b"vanilla-shader").unwrap();
        fs::write(dir.join("assets/game/lang/ru.json"), b"vanilla-lang").unwrap();
        fs::write(dir.join("assets/game/lang/en.json"), b"vanilla-en").unwrap();
        fs::write(dir.join("assets/survival/block.json"), b"{}").unwrap();
    }

    #[test]
    fn matches_release_in_mirror_index_by_rid_and_version() {
        let raw = r#"{
            "entries": [
                {
                    "rid": "win-x64",
                    "manifest": {
                        "optimumVersion": "0.4.11",
                        "supportedGameVersions": ["1.22.7"],
                        "archive": { "filename": "Optimum-v0.4.11-win-x64-overlay.tar.gz", "size": 100, "sha256": "sha256:abc" }
                    },
                    "archiveUrl": "https://alegacy.online/launcher/optimum/Optimum-v0.4.11-win-x64-overlay.tar.gz"
                }
            ]
        }"#;
        let idx: MirrorIndex = serde_json::from_str(raw).unwrap();
        let hit = find_in_mirror_index(&idx, "win-x64", "1.22.7").unwrap();
        assert_eq!(hit.manifest.optimum_version, "0.4.11");
        assert!(hit.archive_url.starts_with("https://alegacy.online/launcher/optimum/"));
        assert!(find_in_mirror_index(&idx, "linux-x64", "1.22.7").is_none());
        assert!(find_in_mirror_index(&idx, "win-x64", "1.22.8").is_none());
    }

    #[test]
    fn verifies_sha256_and_rejects_tampered_overlay() {
        let data = b"hello optimum";
        let hash = format!("sha256:{:x}", Sha256::digest(data));
        assert!(verify_sha256(data, &hash).is_ok());
        assert!(verify_sha256(b"tampered", &hash).is_err());
    }

    #[test]
    fn stages_shadow_runtime_without_touching_game_dir() {
        let root = tempdir().unwrap();
        let game_dir = root.path().join("game");
        let opt_dir = root.path().join("optimum");
        let profiles_dir = root.path().join("profiles");
        setup_mock_game(&game_dir);

        let exe_entry = format!("Optimum-v0.4.11-linux-x64-overlay/{}", game::OPTIMUM_EXECUTABLE);
        let overlay = make_tar_gz(&[
            (exe_entry.as_str(), b"optimum-cli"),
            ("Optimum-v0.4.11-linux-x64-overlay/patcher/Optimum.Patcher", b"patcher-bin"),
            ("Optimum-v0.4.11-linux-x64-overlay/assets/game/shaders/chunkopaque.fsh", b"optimum-shader"),
            ("Optimum-v0.4.11-linux-x64-overlay/assets/game/lang/ru.json", b"optimum-lang"),
            ("Optimum-v0.4.11-linux-x64-overlay/Mods/optimum/modinfo.json", b"{}"),
        ]);
        let manifest = OptimumManifest {
            optimum_version: "0.4.11".into(),
            supported_game_versions: vec!["1.22.7".into()],
            archive: ManifestArchive {
                filename: "overlay.tar.gz".into(),
                size: overlay.len() as u64,
                sha256: format!("sha256:{:x}", Sha256::digest(&overlay)),
            },
        };

        let st = stage_runtime_with_patcher(
            &opt_dir,
            &game_dir,
            "1.22.7",
            &manifest,
            &overlay,
            |staging, overlay_dir| {
                // Проверяем, что верхняя папка-обёртка архива снята
                assert!(overlay_dir.join(game::OPTIMUM_EXECUTABLE).is_file());
                assert!(overlay_dir.join("assets/game/shaders/chunkopaque.fsh").is_file());

                // Имитируем действия `optimum patch`:
                // патчим DLL, cairo-sharp, шейдеры, мержим локализацию и пишем .optimum/manifest.json
                assert!(!fs::symlink_metadata(staging.join(game::EXECUTABLE)).unwrap().file_type().is_symlink());
                assert!(!fs::symlink_metadata(staging.join("VintagestoryLib.dll")).unwrap().file_type().is_symlink());
                assert!(!fs::symlink_metadata(staging.join("Lib/cairo-sharp.dll")).unwrap().file_type().is_symlink());
                assert!(!fs::symlink_metadata(staging.join("assets/game/lang")).unwrap().file_type().is_symlink());

                fs::write(staging.join("VintagestoryLib.dll"), b"patched-lib").unwrap();
                fs::write(staging.join("Lib/cairo-sharp.dll"), b"optimum-cairo").unwrap();
                fs::write(staging.join("Mods/VSEssentials.dll"), b"patched-essentials").unwrap();
                fs::write(staging.join("assets/game/shaders/chunkopaque.fsh"), b"optimum-shader").unwrap();
                fs::write(staging.join("assets/game/lang/ru.json"), b"merged-lang").unwrap();
                fs::create_dir_all(staging.join(".optimum")).unwrap();
                fs::write(staging.join(".optimum/manifest.json"), b"{}").unwrap();
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(st.optimum_version, "0.4.11");
        // Временная папка overlay.staging удалена
        assert!(!opt_dir.join("overlay.staging").exists());

        let rt = runtime_dir(&opt_dir);
        assert_eq!(fs::read(rt.join("VintagestoryLib.dll")).unwrap(), b"patched-lib");
        assert_eq!(fs::read(rt.join("Lib/cairo-sharp.dll")).unwrap(), b"optimum-cairo");
        assert_eq!(fs::read(rt.join("assets/game/shaders/chunkopaque.fsh")).unwrap(), b"optimum-shader");
        assert_eq!(fs::read(rt.join("assets/game/lang/ru.json")).unwrap(), b"merged-lang");
        assert_eq!(fs::read(rt.join("assets/game/lang/en.json")).unwrap(), b"vanilla-en");

        // Исходная папка игры осталась 100% нетронутой!
        assert_eq!(fs::read(game_dir.join("VintagestoryLib.dll")).unwrap(), b"lib-dll-v1");
        assert_eq!(fs::read(game_dir.join("Lib/cairo-sharp.dll")).unwrap(), b"vanilla-cairo");
        assert_eq!(fs::read(game_dir.join("Mods/VSEssentials.dll")).unwrap(), b"essentials");
        assert_eq!(fs::read(game_dir.join("assets/game/shaders/chunkopaque.fsh")).unwrap(), b"vanilla-shader");
        assert_eq!(fs::read(game_dir.join("assets/game/lang/ru.json")).unwrap(), b"vanilla-lang");
        assert!(rt.join("assets/survival/block.json").exists());
        assert!(rt.join("Lib/openal.so").exists());

        let (run_dir, exe) = runtime_executable(&opt_dir, &game_dir).unwrap();
        assert_eq!(run_dir, rt);
        assert_eq!(exe, rt.join(game::EXECUTABLE));

        // Имитируем обновление игры -> требуется переустановка Optimum
        fs::write(game_dir.join("VintagestoryLib.dll"), b"lib-dll-v2-longer").unwrap();
        assert!(runtime_executable(&opt_dir, &game_dir).is_err());

        // Удаление Optimum не затрагивает файлы внутри game_dir!
        fs::create_dir_all(profiles_dir.join("main/.optimum/cache")).unwrap();
        uninstall(&opt_dir, &profiles_dir).unwrap();
        assert!(!rt.exists());
        assert!(!profiles_dir.join("main/.optimum").exists());
        assert_eq!(fs::read(game_dir.join("Lib/openal.so")).unwrap(), b"openal");
        assert_eq!(fs::read(game_dir.join("assets/survival/block.json")).unwrap(), b"{}");
    }

    #[test]
    fn rejects_path_traversal_in_overlay() {
        let root = tempdir().unwrap();
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut tar = Builder::new(&mut enc);
            let mut header = tar::Header::new_gnu();
            header.set_size(4);
            header.set_mode(0o644);
            // Ручная запись пути `../evil` в заголовок tar
            let bytes = header.as_old_mut();
            bytes.name[..7].copy_from_slice(b"../evil");
            header.set_cksum();
            tar.append(&header, &b"boom"[..]).unwrap();
            tar.finish().unwrap();
        }
        let archive = enc.finish().unwrap();
        assert!(extract_overlay(&archive, root.path()).is_err());
        assert!(!root.path().join("../evil").exists());
    }

    #[test]
    fn strips_windows_verbatim_prefix_for_external_cli() {
        assert_eq!(
            strip_windows_verbatim(Path::new(r"\\?\C:\Users\Player\AppData\Roaming\Alegacy\optimum\runtime.staging")),
            PathBuf::from(r"C:\Users\Player\AppData\Roaming\Alegacy\optimum\runtime.staging")
        );
        assert_eq!(
            strip_windows_verbatim(Path::new(r"\\?\UNC\server\share\optimum")),
            PathBuf::from(r"\\server\share\optimum")
        );
        assert_eq!(
            strip_windows_verbatim(Path::new("/home/user/.local/share/Alegacy/optimum")),
            PathBuf::from("/home/user/.local/share/Alegacy/optimum")
        );
    }
}
