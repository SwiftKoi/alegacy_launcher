use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io, path::Path};

use crate::paths;

/// Локальные настройки игрока. Адреса и доступ можно переопределить, пока их не отдаёт сайт.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub game_path: Option<String>,
    pub selected_server: String,
    pub minimize_on_launch: bool,
    pub use_proxy: bool,
    pub launch_args: String,
    pub embers: bool,
    pub dotnet_perf: bool,
    pub use_optimum: bool,
    /// `None` — ещё не спрашивали, `Some("allow")` — авто-отправка логов после игры, `Some("deny")` — отказ.
    pub telemetry_consent: Option<String>,
    pub last_seen_version: Option<String>,
    pub server_passwords: HashMap<String, String>,
    pub server_addresses: HashMap<String, String>,
    pub server_access: HashMap<String, bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            game_path: None,
            selected_server: "main".into(),
            minimize_on_launch: true,
            use_proxy: false,
            launch_args: String::new(),
            embers: true,
            dotnet_perf: false,
            use_optimum: false,
            telemetry_consent: None,
            last_seen_version: None,
            server_passwords: HashMap::new(),
            server_addresses: HashMap::new(),
            server_access: HashMap::new(),
        }
    }
}

impl Settings {
    /// Повреждённый файл не должен мешать запуску: начинаем с настроек по умолчанию.
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        paths::write_private(path, &bytes)
    }
}
