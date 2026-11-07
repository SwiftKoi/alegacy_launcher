use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use sysinfo::{Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, RefreshKind, System};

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
    is_running_named(EXECUTABLE)
}

/// Закрывает игру, которую лаунчер не запускал. Несохранённое в ней пропадёт, поэтому только по кнопке игрока.
/// `false`, если игра осталась открытой: например, запущена от имени администратора.
pub fn force_close() -> bool {
    force_close_named(EXECUTABLE)
}

fn snapshot() -> System {
    let mut system = System::new_with_specifics(RefreshKind::nothing());
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system
}

fn live_processes<'a>(system: &'a System, name: &'a str) -> impl Iterator<Item = &'a Process> {
    system
        .processes()
        .iter()
        .filter(move |(pid, process)| process.name() == name && process.status() != ProcessStatus::Zombie && is_alive(pid.as_u32()))
        .map(|(_, process)| process)
}

fn is_running_named(name: &str) -> bool {
    live_processes(&snapshot(), name).next().is_some()
}

fn force_close_named(name: &str) -> bool {
    for process in live_processes(&snapshot(), name) {
        process.kill();
    }
    let started = Instant::now();
    while is_running_named(name) {
        if started.elapsed() > Duration::from_secs(5) {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    true
}

/// В Windows завершившийся процесс остаётся в списке, пока кто-то держит его дескриптор: оверлей, Discord,
/// драйвер видеокарты. В диспетчере задач его нет, а игру такой «призрак» не даёт запустить.
/// Если открыть процесс не вышло, считаем его живым: `--connect` в настоящую игру хуже лишнего вопроса.
#[cfg(windows)]
fn is_alive(pid: u32) -> bool {
    use std::ffi::c_void;

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true;
        }
        let exited = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
        CloseHandle(handle);
        !exited
    }
}

#[cfg(not(windows))]
fn is_alive(_pid: u32) -> bool {
    true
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

    #[cfg(windows)]
    #[test]
    fn exited_process_with_open_handle_does_not_count_as_running() {
        let dir = tempdir().unwrap();
        let name = "alegacy-exited-probe.exe";
        let probe = dir.path().join(name);
        fs::copy(std::env::current_exe().unwrap(), &probe).unwrap();

        // Child держит дескриптор и после wait, как оверлей или Discord.
        let mut child = std::process::Command::new(&probe).arg("--list").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        child.wait().unwrap();

        assert!(!is_running_named(name));
        drop(child);
    }

    #[test]
    #[ignore = "запускается из force_close_stops_a_running_game"]
    fn probe_keeps_running() {
        thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn force_close_stops_a_running_game() {
        let dir = tempdir().unwrap();
        let name = format!("alegacy-probe{}", std::env::consts::EXE_SUFFIX);
        let probe = dir.path().join(&name);
        fs::copy(std::env::current_exe().unwrap(), &probe).unwrap();

        let mut child = Command::new(&probe)
            .args(["--ignored", "--exact", "game::tests::probe_keeps_running"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while !is_running_named(&name) {
            assert!(started.elapsed() < Duration::from_secs(10), "проба не запустилась");
            thread::sleep(Duration::from_millis(50));
        }

        assert!(force_close_named(&name));
        assert!(!child.wait().unwrap().success());
        assert!(force_close_named(&name));
    }
}
