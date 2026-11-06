use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

pub const EXECUTABLE: &str = if cfg!(windows) { "Vintagestory.exe" } else { "Vintagestory" };

pub fn is_game_dir(dir: &Path) -> bool {
    dir.join(EXECUTABLE).is_file() && dir.join("VintagestoryAPI.dll").is_file()
}

fn candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if cfg!(windows) {
        if let Some(dir) = dirs::config_dir() {
            list.push(dir.join("Vintagestory"));
        }
        if let Some(dir) = dirs::data_local_dir() {
            list.push(dir.join("Programs").join("Vintage Story"));
        }
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(var) {
                list.push(PathBuf::from(dir).join("Vintagestory"));
            }
        }
    } else {
        if let Some(home) = dirs::home_dir() {
            list.push(home.join("ApplicationData").join("Vintagestory"));
            list.push(home.join(".local/share/Vintagestory"));
            list.push(home.join(".local/share/vintagestory"));
            list.push(home.join("Games/Vintagestory"));
            list.push(home.join("Games/vintagestory"));
        }
        list.push(PathBuf::from("/opt/vintagestory"));
        list.push(PathBuf::from("/usr/share/vintagestory"));
    }
    list
}

pub fn find_installed() -> Option<PathBuf> {
    candidates().into_iter().find(|dir| is_game_dir(dir))
}

/// Если игра не запускается (например, нет .NET), версию просто не показываем: запуск сообщит о причине сам.
pub fn read_version(dir: &Path) -> Option<String> {
    let mut child = Command::new(dir.join(EXECUTABLE))
        .arg("--version")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(status) if status.success() => break,
            Some(_) => return None,
            None if started.elapsed() > Duration::from_secs(10) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => thread::sleep(Duration::from_millis(50)),
        }
    }
    let output = child.wait_with_output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_owned)
}

/// Пока клиент открыт, `--connect` уходит в него через именованный канал, новый не стартует,
/// и игрок попал бы на сервер с чужим профилем и модами.
pub fn is_running() -> bool {
    let mut system = System::new_with_specifics(RefreshKind::nothing());
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system.processes().values().any(|process| process.name() == EXECUTABLE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn game_dir_needs_executable_and_api() {
        let dir = tempdir().unwrap();
        assert!(!is_game_dir(dir.path()));
        fs::write(dir.path().join(EXECUTABLE), b"").unwrap();
        assert!(!is_game_dir(dir.path()));
        fs::write(dir.path().join("VintagestoryAPI.dll"), b"").unwrap();
        assert!(is_game_dir(dir.path()));
    }
}
