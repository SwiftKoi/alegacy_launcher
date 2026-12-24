use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use sysinfo::{MemoryRefreshKind, Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, RefreshKind, System};

pub const EXECUTABLE: &str = if cfg!(windows) { "Vintagestory.exe" } else { "Vintagestory" };
pub const OPTIMUM_EXECUTABLE: &str = if cfg!(windows) { "optimum.exe" } else { "optimum" };

const LOW_RAM_THRESHOLD_BYTES: u64 = 12 * 1024 * 1024 * 1024;

/// Оптимизированные переменные среды .NET 9/10 для клиента Vintage Story:
/// - Server GC + DATAS: параллельная сборка мусора без лишнего раздувания памяти
/// - Dynamic PGO + QuickJitForLoops + ReadyToRun: ускорение старта и горячих циклов рендера/тесселяции
/// - На ПК с <= 12 ГБ ОЗУ дополнительно ограничивает порог высокого потребления памяти (75%), чтобы не уходить в swap.
pub fn dotnet_perf_env() -> Vec<(&'static str, &'static str)> {
    let mut sys = System::new_with_specifics(RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()));
    sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
    dotnet_perf_env_for_ram(sys.total_memory())
}

pub fn dotnet_perf_env_for_ram(total_ram_bytes: u64) -> Vec<(&'static str, &'static str)> {
    let mut vars = vec![
        ("DOTNET_gcServer", "1"),
        ("DOTNET_GCDynamicAdaptationMode", "1"),
        ("DOTNET_TieredPGO", "1"),
        ("DOTNET_TC_QuickJitForLoops", "1"),
        ("DOTNET_ReadyToRun", "1"),
    ];
    if total_ram_bytes > 0 && total_ram_bytes <= LOW_RAM_THRESHOLD_BYTES {
        vars.push(("DOTNET_GCHighMemoryPercent", "75"));
    }
    vars
}

/// На Linux-ноутбуках с гибридной графикой (Intel/AMD iGPU + дискретная NVIDIA или AMD)
/// возвращает переменные PRIME-оффлоада, чтобы игра не запускалась на встройке.
/// Уже заданные пользователем переменные не перезаписываются.
#[cfg(target_os = "linux")]
pub fn discrete_gpu_env() -> Vec<(&'static str, &'static str)> {
    discrete_gpu_env_from(Path::new("/sys/class/drm"), Path::new("/dev/nvidiactl").exists())
        .into_iter()
        .filter(|(k, _)| std::env::var_os(k).is_none())
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn discrete_gpu_env() -> Vec<(&'static str, &'static str)> {
    Vec::new()
}

#[cfg(any(target_os = "linux", test))]
fn discrete_gpu_env_from(drm_dir: &Path, has_nvidia_dev: bool) -> Vec<(&'static str, &'static str)> {
    let Ok(entries) = std::fs::read_dir(drm_dir) else {
        return Vec::new();
    };
    let mut has_boot_gpu = false;
    let mut has_discrete_nvidia = false;
    let mut has_discrete_amd = false;

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let Some(rest) = name_str.strip_prefix("card") else { continue };
        if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let dev = entry.path().join("device");
        let Ok(vendor) = std::fs::read_to_string(dev.join("vendor")) else { continue };
        let Ok(boot) = std::fs::read_to_string(dev.join("boot_vga")) else { continue };
        let vendor = vendor.trim();
        let is_boot = boot.trim() == "1";
        if is_boot {
            has_boot_gpu = true;
        } else if vendor.eq_ignore_ascii_case("0x10de") {
            has_discrete_nvidia = true;
        } else if vendor.eq_ignore_ascii_case("0x1002") {
            has_discrete_amd = true;
        }
    }

    if !has_boot_gpu {
        return Vec::new();
    }
    if has_discrete_nvidia && has_nvidia_dev {
        vec![
            ("__NV_PRIME_RENDER_OFFLOAD", "1"),
            ("__VK_LAYER_NV_optimus", "NVIDIA_only"),
            ("__GLX_VENDOR_LIBRARY_NAME", "nvidia"),
        ]
    } else if has_discrete_amd {
        vec![("DRI_PRIME", "1")]
    } else {
        Vec::new()
    }
}

/// Читает версию игры из `assets/version-*.txt` (быстро и без запуска процесса), с фолбэком на `--version`.
pub fn detect_version_fast(dir: &Path) -> Option<String> {
    if let Ok(entries) = std::fs::read_dir(dir.join("assets")) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if let Some(rest) = s.strip_prefix("version-").and_then(|v| v.strip_suffix(".txt")) {
                let ver = rest.trim();
                if !ver.is_empty() {
                    return Some(ver.to_owned());
                }
            }
        }
    }
    read_version(dir).map(|raw| normalize_version(&raw))
}

pub fn normalize_version(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    trimmed.split_whitespace().next().unwrap_or(trimmed).to_owned()
}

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
    is_running_named(EXECUTABLE) || is_running_named(OPTIMUM_EXECUTABLE)
}

/// Закрывает игру, которую лаунчер не запускал. Несохранённое в ней пропадёт, поэтому только по кнопке игрока.
/// `false`, если игра осталась открытой: например, запущена от имени администратора.
pub fn force_close() -> bool {
    let a = force_close_named(EXECUTABLE);
    let b = force_close_named(OPTIMUM_EXECUTABLE);
    a && b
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
    fn discrete_gpu_env_selects_nvidia_or_amd_prime_on_hybrid_systems() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("card0/device")).unwrap();
        fs::create_dir_all(dir.path().join("card1/device")).unwrap();
        fs::write(dir.path().join("card0/device/vendor"), "0x10de\n").unwrap();
        fs::write(dir.path().join("card0/device/boot_vga"), "0\n").unwrap();
        fs::write(dir.path().join("card1/device/vendor"), "0x8086\n").unwrap();
        fs::write(dir.path().join("card1/device/boot_vga"), "1\n").unwrap();

        let nv = discrete_gpu_env_from(dir.path(), true);
        assert!(nv.contains(&("__NV_PRIME_RENDER_OFFLOAD", "1")));
        assert!(nv.contains(&("__GLX_VENDOR_LIBRARY_NAME", "nvidia")));
        // Без проприетарного драйвера /dev/nvidiactl не форсим GLX_VENDOR_LIBRARY_NAME=nvidia
        assert!(discrete_gpu_env_from(dir.path(), false).is_empty());

        fs::write(dir.path().join("card0/device/vendor"), "0x1002\n").unwrap();
        assert_eq!(discrete_gpu_env_from(dir.path(), false), vec![("DRI_PRIME", "1")]);
    }

    #[test]
    fn dotnet_perf_env_adapts_to_ram() {
        let low = dotnet_perf_env_for_ram(8 * 1024 * 1024 * 1024);
        assert!(low.contains(&("DOTNET_gcServer", "1")));
        assert!(low.contains(&("DOTNET_TieredPGO", "1")));
        assert!(low.contains(&("DOTNET_GCHighMemoryPercent", "75")));

        let high = dotnet_perf_env_for_ram(32 * 1024 * 1024 * 1024);
        assert!(high.contains(&("DOTNET_gcServer", "1")));
        assert!(!high.iter().any(|(k, _)| *k == "DOTNET_GCHighMemoryPercent"));
    }

    #[test]
    fn detect_version_reads_marker_and_normalizes() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("assets")).unwrap();
        fs::write(dir.path().join("assets/version-1.22.7.txt"), b"").unwrap();
        assert_eq!(detect_version_fast(dir.path()).as_deref(), Some("1.22.7"));
        assert_eq!(normalize_version("v1.22.8 (Stable)"), "1.22.8");
    }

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
