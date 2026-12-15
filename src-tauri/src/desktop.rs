//! На Wayland значок окна берётся из ярлыка с именем `<app_id>.desktop`, поэтому лаунчер регистрирует себя сам.

use std::{
    fs, io,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const APP_ID: &str = "alegacy-launcher";
const ICON: &[u8] = include_bytes!("../icons/icon.png");
const WINTER_ICON: &[u8] = include_bytes!("../../src/assets/icon-winter.png");

/// Правила кавычек из спецификации Desktop Entry: путь к лаунчеру может содержать пробелы.
fn quote_exec(path: &str) -> String {
    let mut quoted = String::from("\"");
    for ch in path.chars() {
        if matches!(ch, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    quoted.replace('%', "%%")
}

fn desktop_entry(exec: &str, icon: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Alegacy\nComment=Лаунчер Alegacy\nExec={}\nIcon={}\nTerminal=false\nCategories=Game;\nStartupWMClass={APP_ID}\n",
        quote_exec(exec),
        icon.display()
    )
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    if fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(true)
}

fn install(data_dir: &Path, exec: &str, winter: bool) -> io::Result<bool> {
    // Plasma кеширует значки по пути. Сохраняем app_id закреплённого ярлыка и меняем только Icon.
    let (suffix, bytes) = if winter { ("-winter", WINTER_ICON) } else { ("", ICON) };
    let icon_path = data_dir.join(format!("icons/hicolor/512x512/apps/{APP_ID}{suffix}.png"));
    let icon = write_if_changed(&icon_path, bytes)?;
    let entry = write_if_changed(&data_dir.join(format!("applications/{APP_ID}.desktop")), desktop_entry(exec, &icon_path).as_bytes())?;
    Ok(icon || entry)
}

/// Plasma ищет значок окна в своём кэше приложений, поэтому новый ярлык надо добавить туда до показа окна.
fn refresh_kde_cache() {
    for tool in ["kbuildsycoca6", "kbuildsycoca5"] {
        let Ok(mut child) = Command::new(tool).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
            continue;
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !matches!(child.try_wait(), Ok(Some(_)) | Err(_)) {
            thread::sleep(Duration::from_millis(50));
        }
        return;
    }
}

/// Без значка лаунчер работает, поэтому ошибки здесь не мешают запуску.
pub fn register(winter: bool) {
    if !cfg!(target_os = "linux") {
        return;
    }
    // Внутри AppImage путь процесса временный, настоящий файл указан в $APPIMAGE.
    let exec = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok());
    if let (Some(data_dir), Some(exec)) = (dirs::data_dir(), exec) {
        if install(&data_dir, &exec.to_string_lossy(), winter).unwrap_or(false) {
            refresh_kde_cache();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn exec_path_with_spaces_and_specials_is_quoted() {
        assert_eq!(quote_exec("/home/a b/$x\"y"), "\"/home/a b/\\$x\\\"y\"");
        assert_eq!(quote_exec("/a%b"), "\"/a%%b\"");
    }

    #[test]
    fn install_writes_entry_named_after_app_id() {
        let dir = tempdir().unwrap();
        assert!(install(dir.path(), "/opt/alegacy launcher", false).unwrap());
        assert!(!install(dir.path(), "/opt/alegacy launcher", false).unwrap());

        let entry = fs::read_to_string(dir.path().join("applications/alegacy-launcher.desktop")).unwrap();
        assert!(entry.contains("Exec=\"/opt/alegacy launcher\"\n"));
        let icon = dir.path().join("icons/hicolor/512x512/apps/alegacy-launcher.png");
        assert!(entry.contains(&format!("Icon={}\n", icon.display())));
        assert_eq!(fs::read(icon).unwrap(), ICON);
    }

    #[test]
    fn winter_icon_uses_a_distinct_path_and_restores_the_same_shortcut() {
        let dir = tempdir().unwrap();
        let shortcut = dir.path().join("applications/alegacy-launcher.desktop");
        let exec = "/opt/Alegacy.AppImage";
        assert!(install(dir.path(), exec, false).unwrap());
        let regular = fs::read_to_string(&shortcut).unwrap();
        assert!(install(dir.path(), exec, true).unwrap());
        let winter = fs::read_to_string(&shortcut).unwrap();
        assert_eq!(winter, regular.replace("alegacy-launcher.png", "alegacy-launcher-winter.png"));
        let icon = dir.path().join("icons/hicolor/512x512/apps/alegacy-launcher-winter.png");
        assert_eq!(fs::read(icon).unwrap(), WINTER_ICON);
        assert_ne!(WINTER_ICON, ICON);
        assert!(!install(dir.path(), exec, true).unwrap());
        assert!(install(dir.path(), exec, false).unwrap());
        assert_eq!(fs::read_to_string(&shortcut).unwrap(), regular);
    }
}
