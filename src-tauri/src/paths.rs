use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Папка лаунчера: настройки и профили серверов.
pub fn launcher_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("Alegacy")
}

pub fn settings_file() -> PathBuf {
    launcher_dir().join("settings.json")
}

pub fn profiles_dir() -> PathBuf {
    launcher_dir().join("profiles")
}

pub fn thumbnails_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(launcher_dir).join("Alegacy").join("thumbnails")
}

pub fn user_mods_dir() -> PathBuf {
    launcher_dir().join("user-mods")
}

pub fn optimum_dir() -> PathBuf {
    launcher_dir().join("optimum")
}

/// Обычная папка данных игры: на Linux `~/.config`, на Windows `%APPDATA%`.
pub fn default_game_data_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("VintagestoryData"))
}

/// Атомарная запись с правами только для владельца: в файлах лежат вход в игру и пароли серверов.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}
