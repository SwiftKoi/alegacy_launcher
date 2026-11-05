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

fn install(data_dir: &Path, exec: &str) -> io::Result<bool> {
    // Полный путь: Plasma не увидит новую папку темы значков до своего перезапуска.
    let icon_path = data_dir.join(format!("icons/hicolor/512x512/apps/{APP_ID}.png"));
    let icon = write_if_changed(&icon_path, ICON)?;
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
pub fn register() {
    if !cfg!(target_os = "linux") {
        return;
    }
    // Внутри AppImage путь процесса временный, настоящий файл указан в $APPIMAGE.
    let exec = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok());
    if let (Some(data_dir), Some(exec)) = (dirs::data_dir(), exec) {
        if install(&data_dir, &exec.to_string_lossy()).unwrap_or(false) {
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
        assert!(install(dir.path(), "/opt/alegacy launcher").unwrap());
        assert!(!install(dir.path(), "/opt/alegacy launcher").unwrap());

        let entry = fs::read_to_string(dir.path().join("applications/alegacy-launcher.desktop")).unwrap();
        assert!(entry.contains("Exec=\"/opt/alegacy launcher\"\n"));
        let icon = dir.path().join("icons/hicolor/512x512/apps/alegacy-launcher.png");
        assert!(entry.contains(&format!("Icon={}\n", icon.display())));
        assert_eq!(fs::read(icon).unwrap(), ICON);
    }
}
