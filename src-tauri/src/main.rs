#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod client_settings;
mod desktop;
mod game;
mod mods;
mod modsdrive;
mod news;
mod optimum;
mod optional;
mod paths;
mod ping;
mod profile;
mod reports;
mod screenshots;
mod settings;
mod siteview;
mod status;
mod updates;
mod usermods;

use serde::{Deserialize, Serialize};
use settings::Settings;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    thread,
    time::Instant,
};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

const SERVERS: &str = include_str!("../servers.json");
const CHANGELOG: &str = include_str!("../changelog.json");
/// Если игра закрылась быстрее, она не успела открыть свой лог: причину ищем в выводе процесса.
const QUICK_EXIT_SECONDS: u64 = 15;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerConfig {
    id: String,
    name: String,
    address: String,
    #[serde(default)]
    proxy_address: Option<String>,
    #[serde(default)]
    mods_archive: Option<String>,
    /// Архив модов закрыт паролем игрового сервера.
    #[serde(default)]
    mods_password: bool,
    /// Папка на Google Диске на случай, если сайт недоступен.
    #[serde(default)]
    mods_folder: Option<String>,
    /// Есть в общем списке серверов Vintage Story, поэтому видно его онлайн.
    #[serde(default)]
    listed: bool,
    restricted: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerView {
    id: String,
    name: String,
    address: String,
    direct_address: String,
    proxy_address: Option<String>,
    restricted: bool,
    access: bool,
    has_password: bool,
}

#[derive(Serialize)]
struct StatusView {
    id: String,
    online: bool,
    players: Option<u32>,
    max: Option<u32>,
}

#[derive(Serialize)]
struct PingView {
    id: String,
    direct: Option<u32>,
    proxy: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GameView {
    path: Option<String>,
    version: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppView {
    settings: PublicSettings,
    servers: Vec<ServerView>,
    game: GameView,
    running_server: Option<String>,
}

/// Пароли в интерфейс не отдаём, только признак, что он сохранён.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicSettings {
    selected_server: String,
    minimize_on_launch: bool,
    use_proxy: bool,
    launch_args: String,
    embers: bool,
    dotnet_perf: bool,
    use_optimum: bool,
    telemetry_consent: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsPatch {
    minimize_on_launch: Option<bool>,
    launch_args: Option<String>,
    embers: Option<bool>,
    dotnet_perf: Option<bool>,
    use_optimum: Option<bool>,
    telemetry_consent: Option<String>,
}

#[derive(Debug, Serialize)]
struct AppError {
    code: &'static str,
    message: String,
}

impl AppError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    fn io(error: std::io::Error) -> Self {
        Self::new("io", error.to_string())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameExited {
    server: String,
    success: bool,
    log_path: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangelogHighlight {
    title: String,
    text: String,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    cta: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangelogItem {
    tag: String,
    text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangelogEntry {
    version: String,
    date: String,
    title: String,
    #[serde(default)]
    subtitle: Option<String>,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    silent: bool,
    #[serde(default)]
    highlights: Vec<ChangelogHighlight>,
    #[serde(default)]
    items: Vec<ChangelogItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangelogView {
    current_version: String,
    updated_from: Option<String>,
    entries: Vec<ChangelogEntry>,
}

struct AppState {
    settings: Mutex<Settings>,
    servers: Vec<ServerConfig>,
    changelog: Vec<ChangelogEntry>,
    updated_from: Mutex<Option<String>>,
    checking_update: AtomicBool,
    update_status: Mutex<updates::UpdateStatus>,
    #[cfg_attr(debug_assertions, allow(dead_code))]
    ready_update: Mutex<Option<updates::Ready>>,
    running: Mutex<Option<String>>,
    /// Версию узнаём запуском игры, поэтому запоминаем её для текущей папки.
    version: Mutex<Option<(String, Option<String>)>>,
    syncing_mods: AtomicBool,
    installing_optimum: AtomicBool,
}

impl AppState {
    fn game_version(&self, path: &str) -> Option<String> {
        let mut cache = self.version.lock().unwrap();
        if let Some((cached, version)) = cache.as_ref() {
            if cached == path {
                return version.clone();
            }
        }
        let version = game::detect_version_fast(Path::new(path));
        *cache = Some((path.to_owned(), version.clone()));
        version
    }

    fn store(&self, change: impl FnOnce(&mut Settings)) -> Result<(), AppError> {
        let mut settings = self.settings.lock().unwrap();
        change(&mut settings);
        settings.save(&paths::settings_file()).map_err(AppError::io)
    }

    fn server_view(&self, server: &ServerConfig, settings: &Settings) -> ServerView {
        ServerView {
            id: server.id.clone(),
            name: server.name.clone(),
            address: resolved_address(server, settings),
            direct_address: resolved_address(server, &Settings { use_proxy: false, ..settings.clone() }),
            proxy_address: server.proxy_address.clone(),
            restricted: server.restricted,
            access: has_access(server, settings),
            has_password: settings.server_passwords.contains_key(&server.id),
        }
    }

    fn view(&self) -> AppView {
        let settings = self.settings.lock().unwrap().clone();
        let path = settings.game_path.clone();
        AppView {
            servers: self.servers.iter().map(|server| self.server_view(server, &settings)).collect(),
            game: GameView {
                version: path.as_deref().and_then(|dir| self.game_version(dir)),
                path,
            },
            settings: PublicSettings {
                selected_server: settings.selected_server,
                minimize_on_launch: settings.minimize_on_launch,
                use_proxy: settings.use_proxy,
                launch_args: settings.launch_args,
                embers: settings.embers,
                dotnet_perf: settings.dotnet_perf,
                use_optimum: settings.use_optimum,
                telemetry_consent: settings.telemetry_consent,
            },
            running_server: self.running.lock().unwrap().clone(),
        }
    }
}

fn resolved_address(server: &ServerConfig, settings: &Settings) -> String {
    if let Some(address) = settings.server_addresses.get(&server.id) {
        return address.clone();
    }
    server
        .proxy_address
        .as_ref()
        .filter(|_| settings.use_proxy)
        .unwrap_or(&server.address)
        .clone()
}

/// Пока нет входа через сайт, доступ задаётся локально. Реально пускает или нет только whitelist сервера.
fn has_access(server: &ServerConfig, settings: &Settings) -> bool {
    !server.restricted || settings.server_access.get(&server.id).copied().unwrap_or(true)
}

/// Сохранённый выбор может устареть: сервер убрали или доступ к нему закрыли.
fn usable_server(servers: &[ServerConfig], settings: &Settings) -> String {
    servers
        .iter()
        .find(|server| server.id == settings.selected_server && has_access(server, settings))
        .or_else(|| servers.iter().find(|server| has_access(server, settings)))
        .map_or_else(|| settings.selected_server.clone(), |server| server.id.clone())
}

fn profile_dirs(servers: &[ServerConfig]) -> Vec<PathBuf> {
    servers.iter().map(|server| paths::profiles_dir().join(&server.id)).collect()
}

fn settings_file(state: &AppState) -> &'static str {
    let game_path = state.settings.lock().unwrap().game_path.clone();
    game_path.map_or(profile::OFFICIAL_SETTINGS, |dir| profile::settings_file(Path::new(&dir)))
}

fn prepare_profile(servers: &[ServerConfig], id: &str, file: &str) -> std::io::Result<PathBuf> {
    let profile = paths::profiles_dir().join(id);
    let others: Vec<PathBuf> = profile_dirs(servers).into_iter().filter(|dir| *dir != profile).collect();
    let user_mods = usermods::paths_for(&paths::user_mods_dir(), id);
    profile::prepare(&profile, file, paths::default_game_data_dir().as_deref(), &others, &user_mods)?;
    Ok(profile)
}

/// Игра держит файлы модов открытыми и при выходе перезаписывает свои настройки.
fn require_game_closed(state: &AppState) -> Result<(), AppError> {
    if state.running.lock().unwrap().is_some() || game::is_running() {
        return Err(AppError::new("game_running", "Закройте Vintage Story и попробуйте снова"));
    }
    Ok(())
}

fn mod_scopes(servers: &[ServerConfig]) -> Vec<String> {
    std::iter::once(usermods::ALL.to_string()).chain(servers.iter().map(|server| server.id.clone())).collect()
}

fn message_error(code: &'static str) -> impl Fn(String) -> AppError {
    move |message| AppError::new(code, message)
}

fn screenshots_folder() -> Result<PathBuf, AppError> {
    screenshots::folder().ok_or_else(|| AppError::new("no_pictures", "Не найдена папка изображений"))
}

#[derive(Serialize)]
struct ClientSettingsView {
    catalog: &'static [client_settings::Setting],
    values: serde_json::Map<String, serde_json::Value>,
    locked: bool,
}

#[derive(Serialize)]
struct UserModsView {
    mods: Vec<usermods::UserMod>,
    scopes: Vec<(String, String)>,
    optional: Vec<optional::OptionalMod>,
}

fn set_update_status(app: &AppHandle, state: &AppState, status: updates::UpdateStatus) {
    *state.update_status.lock().unwrap() = status.clone();
    let _ = app.emit("update-state", status);
}

#[tauri::command]
fn get_update_state(state: State<'_, AppState>) -> updates::UpdateStatus {
    state.update_status.lock().unwrap().clone()
}

/// Проверяет и в фоне скачивает обновление лаунчера, отправляя события `update-state`.
/// При фоновой проверке (`manual = false`) сетевые ошибки не мешают играть; при ручной — показываются в UI.
#[tauri::command]
async fn check_update(manual: Option<bool>, app: AppHandle, state: State<'_, AppState>) -> Result<updates::UpdateStatus, AppError> {
    let manual = manual.unwrap_or(false);
    #[cfg(debug_assertions)]
    {
        let simulate = std::env::var_os("ALEGACY_SIMULATE_UPDATE").is_some();
        if !manual && !simulate {
            return Ok(updates::UpdateStatus::idle());
        }
        if state.checking_update.swap(true, Ordering::SeqCst) {
            return Ok(state.update_status.lock().unwrap().clone());
        }
        let demo_app = app.clone();
        set_update_status(&app, &state, updates::UpdateStatus::checking());
        tauri::async_runtime::spawn(async move {
            tauri::async_runtime::spawn_blocking(|| thread::sleep(std::time::Duration::from_millis(600))).await.ok();
            let total: u64 = 82 * 1024 * 1024;
            let ver = "0.3.3".to_string();
            for step in 0..=16u64 {
                let st = demo_app.state::<AppState>();
                let status = if step < 16 {
                    updates::UpdateStatus::downloading(ver.clone(), total * step / 16, total)
                } else {
                    updates::UpdateStatus::ready(ver.clone(), total)
                };
                set_update_status(&demo_app, &st, status);
                if step < 16 {
                    tauri::async_runtime::spawn_blocking(|| thread::sleep(std::time::Duration::from_millis(220))).await.ok();
                }
            }
            demo_app.state::<AppState>().checking_update.store(false, Ordering::SeqCst);
        });
        return Ok(updates::UpdateStatus::checking());
    }
    #[cfg(not(debug_assertions))]
    {
        if let Some((update, bytes)) = state.ready_update.lock().unwrap().as_ref() {
            let ready = updates::UpdateStatus::ready(update.version.clone(), bytes.len() as u64);
            set_update_status(&app, &state, ready.clone());
            return Ok(ready);
        }
        if state.checking_update.swap(true, Ordering::SeqCst) {
            return Ok(state.update_status.lock().unwrap().clone());
        }
        set_update_status(&app, &state, updates::UpdateStatus::checking());

        let emitter = app.clone();
        let result = updates::fetch(&app, move |status| {
            let st = emitter.state::<AppState>();
            set_update_status(&emitter, &st, status);
        })
        .await;
        state.checking_update.store(false, Ordering::SeqCst);

        let final_status = match result {
            Ok(Some(ready)) => {
                let version = ready.0.version.clone();
                let total = ready.1.len() as u64;
                *state.ready_update.lock().unwrap() = Some(ready);
                updates::UpdateStatus::ready(version, total)
            }
            Ok(None) => updates::UpdateStatus::up_to_date(),
            Err(error) => {
                eprintln!("обновление лаунчера: {error}");
                if manual {
                    updates::UpdateStatus::error(None, format!("Не удалось проверить обновления: {error}"))
                } else {
                    updates::UpdateStatus::idle()
                }
            }
        };
        set_update_status(&app, &state, final_status.clone());
        Ok(final_status)
    }
}

#[tauri::command]
async fn install_update(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    #[cfg(debug_assertions)]
    {
        let ver = state
            .update_status
            .lock()
            .unwrap()
            .version
            .clone()
            .unwrap_or_else(|| "0.3.3".into());
        set_update_status(&app, &state, updates::UpdateStatus::installing(ver));
        tauri::async_runtime::spawn_blocking(|| thread::sleep(std::time::Duration::from_millis(1600))).await.ok();
        set_update_status(&app, &state, updates::UpdateStatus::up_to_date());
        return Ok(());
    }
    #[cfg(not(debug_assertions))]
    {
        require_game_closed(&state)?;
        let ready = state.ready_update.lock().unwrap().take();
        let Some((update, bytes)) = ready else {
            return Err(AppError::new("no_update", "Обновление ещё не загружено"));
        };
        let version = update.version.clone();
        set_update_status(&app, &state, updates::UpdateStatus::installing(version.clone()));
        // Даём WebView кадр на отрисовку оверлея установки перед синхронной заменой бинарника/NSIS.
        tauri::async_runtime::spawn_blocking(|| thread::sleep(std::time::Duration::from_millis(120))).await.ok();

        let install_res = tauri::async_runtime::spawn_blocking(move || {
            let res = update.install(&bytes);
            (update, bytes, res)
        })
        .await
        .map_err(|error| AppError::new("update_failed", error.to_string()))?;

        let (update, bytes, res) = install_res;
        if let Err(error) = res {
            let msg = error.to_string();
            *state.ready_update.lock().unwrap() = Some((update, bytes));
            set_update_status(&app, &state, updates::UpdateStatus::error(Some(version), msg.clone()));
            return Err(AppError::new("update_failed", msg));
        }
        app.restart()
    }
}

#[tauri::command]
async fn list_screenshots() -> Result<Vec<screenshots::Screenshot>, AppError> {
    let mut shots = screenshots::list(&screenshots_folder()?).map_err(AppError::io)?;
    screenshots::attach_thumbs(&paths::thumbnails_dir(), &mut shots);
    Ok(shots)
}

#[tauri::command]
async fn screenshot_thumbnail(name: String) -> Result<PathBuf, AppError> {
    let shots = screenshots::list(&screenshots_folder()?).map_err(AppError::io)?;
    let shot = shots.iter().find(|shot| shot.name == name).ok_or_else(|| AppError::new("bad_name", "Такого скриншота нет"))?;
    let target = screenshots::thumb_path(&paths::thumbnails_dir(), shot);
    if !target.is_file() {
        let source = shot.path.clone();
        let output = target.clone();
        tauri::async_runtime::spawn_blocking(move || screenshots::make_thumb(&source, &output))
            .await
            .map_err(|error| AppError::new("thumbnail", error.to_string()))?
            .map_err(message_error("thumbnail"))?;
    }
    Ok(target)
}

#[tauri::command]
async fn delete_screenshot(name: String) -> Result<(), AppError> {
    let path = screenshots::resolve(&screenshots_folder()?, &name).ok_or_else(|| AppError::new("bad_name", "Такого скриншота нет"))?;
    fs::remove_file(path).map_err(AppError::io)
}

#[tauri::command]
fn open_screenshots_folder(app: AppHandle) -> Result<(), AppError> {
    let folder = screenshots_folder()?;
    fs::create_dir_all(&folder).map_err(AppError::io)?;
    app.opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(|error| AppError::new("open_failed", error.to_string()))
}

#[tauri::command]
async fn get_client_settings(state: State<'_, AppState>) -> Result<ClientSettingsView, AppError> {
    let selected = state.settings.lock().unwrap().selected_server.clone();
    let file = settings_file(&state);
    let locked = state.running.lock().unwrap().is_some() || game::is_running();
    let profile = if locked {
        paths::profiles_dir().join(&selected)
    } else {
        prepare_profile(&state.servers, &selected, file).map_err(AppError::io)?
    };
    Ok(ClientSettingsView {
        catalog: client_settings::CATALOG,
        values: client_settings::read_values(&profile, file).map_err(message_error("client_settings"))?,
        locked,
    })
}

#[tauri::command]
async fn set_client_setting(key: String, value: serde_json::Value, both: bool, state: State<'_, AppState>) -> Result<(), AppError> {
    require_game_closed(&state)?;
    let selected = state.settings.lock().unwrap().selected_server.clone();
    let targets: Vec<String> = if both { state.servers.iter().map(|server| server.id.clone()).collect() } else { vec![selected] };
    let file = settings_file(&state);
    for id in targets {
        let profile = prepare_profile(&state.servers, &id, file).map_err(AppError::io)?;
        client_settings::set_value(&profile, file, &key, &value).map_err(message_error("client_settings"))?;
    }
    Ok(())
}

fn user_mods_view(servers: &[ServerConfig]) -> UserModsView {
    let scopes = mod_scopes(servers);
    let builds: Vec<(String, PathBuf)> =
        servers.iter().map(|server| (server.id.clone(), paths::profiles_dir().join(&server.id).join("Mods"))).collect();
    let names = std::iter::once((usermods::ALL.to_string(), "Все серверы".to_string()))
        .chain(servers.iter().map(|server| (server.id.clone(), server.name.clone())))
        .collect();
    let mods = usermods::list(&paths::user_mods_dir(), &scopes, &builds);
    let optional = optional::list(&mods);
    UserModsView { mods, scopes: names, optional }
}

async fn user_mods_view_async(state: &AppState) -> Result<UserModsView, AppError> {
    let servers = state.servers.clone();
    tauri::async_runtime::spawn_blocking(move || user_mods_view(&servers))
        .await
        .map_err(|error| AppError::new("user_mods", error.to_string()))
}

#[tauri::command]
async fn list_user_mods(state: State<'_, AppState>) -> Result<UserModsView, AppError> {
    user_mods_view_async(&state).await
}

#[tauri::command]
async fn add_user_mod(app: AppHandle, state: State<'_, AppState>) -> Result<UserModsView, AppError> {
    require_game_closed(&state)?;
    let picked = app.dialog().file().set_title("Файл мода").add_filter("Мод Vintage Story", &["zip"]).blocking_pick_file();
    if let Some(file) = picked {
        let path = file.into_path().map_err(|error| AppError::new("io", error.to_string()))?;
        usermods::add(&paths::user_mods_dir(), &mod_scopes(&state.servers), &path).map_err(message_error("user_mods"))?;
    }
    user_mods_view_async(&state).await
}

#[tauri::command]
async fn install_optional_mod(id: String, state: State<'_, AppState>) -> Result<UserModsView, AppError> {
    require_game_closed(&state)?;
    optional::install(&paths::user_mods_dir(), &mod_scopes(&state.servers), &id).map_err(message_error("user_mods"))?;
    user_mods_view_async(&state).await
}

#[tauri::command]
async fn get_optimum_status(check_remote: Option<bool>, state: State<'_, AppState>) -> Result<optimum::OptimumStatus, AppError> {
    let settings = state.settings.lock().unwrap().clone();
    let game_dir = settings
        .game_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|dir| game::is_game_dir(dir));
    let enabled = settings.use_optimum;
    let remote = check_remote.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        optimum::status(&paths::optimum_dir(), game_dir.as_deref(), enabled, remote)
    })
    .await
    .map_err(|error| AppError::new("optimum", error.to_string()))
}

#[tauri::command]
async fn install_optimum(app: AppHandle, state: State<'_, AppState>) -> Result<optimum::OptimumStatus, AppError> {
    require_game_closed(&state)?;
    let game_dir = state
        .settings
        .lock()
        .unwrap()
        .game_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|dir| game::is_game_dir(dir))
        .ok_or_else(|| AppError::new("no_game", "Сначала укажите папку с Vintage Story"))?;
    if state.installing_optimum.swap(true, Ordering::SeqCst) {
        return Err(AppError::new("optimum_busy", "Optimum уже устанавливается"));
    }

    let app_handle = app.clone();
    let gd = game_dir.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        optimum::install(&paths::optimum_dir(), &gd, |progress| {
            let _ = app_handle.emit("optimum-progress", progress);
        })
    })
    .await;
    state.installing_optimum.store(false, Ordering::SeqCst);

    result
        .map_err(|e| AppError::new("optimum", e.to_string()))?
        .map_err(message_error("optimum"))?;

    state.store(|settings| settings.use_optimum = true)?;
    Ok(optimum::status(&paths::optimum_dir(), Some(&game_dir), true, false))
}

#[tauri::command]
async fn set_optimum_enabled(enabled: bool, state: State<'_, AppState>) -> Result<optimum::OptimumStatus, AppError> {
    let game_dir = state
        .settings
        .lock()
        .unwrap()
        .game_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|dir| game::is_game_dir(dir));
    if enabled {
        let dir = game_dir
            .as_deref()
            .ok_or_else(|| AppError::new("no_game", "Сначала укажите папку с Vintage Story"))?;
        optimum::runtime_executable(&paths::optimum_dir(), dir).map_err(message_error("optimum"))?;
    }
    state.store(|settings| settings.use_optimum = enabled)?;
    Ok(optimum::status(&paths::optimum_dir(), game_dir.as_deref(), enabled, false))
}

#[tauri::command]
async fn remove_optimum(state: State<'_, AppState>) -> Result<optimum::OptimumStatus, AppError> {
    require_game_closed(&state)?;
    let game_dir = state
        .settings
        .lock()
        .unwrap()
        .game_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|dir| game::is_game_dir(dir));
    tauri::async_runtime::spawn_blocking(|| optimum::uninstall(&paths::optimum_dir(), &paths::profiles_dir()))
        .await
        .map_err(|error| AppError::new("optimum", error.to_string()))?
        .map_err(message_error("optimum"))?;
    state.store(|settings| settings.use_optimum = false)?;
    Ok(optimum::status(&paths::optimum_dir(), game_dir.as_deref(), false, false))
}

#[tauri::command]
fn open_logs_folder(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    let selected = state.settings.lock().unwrap().selected_server.clone();
    let folder = paths::profiles_dir().join(selected).join("Logs");
    fs::create_dir_all(&folder).map_err(AppError::io)?;
    app.opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(|error| AppError::new("open_failed", error.to_string()))
}

#[tauri::command]
async fn clear_cache(state: State<'_, AppState>) -> Result<u64, AppError> {
    require_game_closed(&state)?;
    tauri::async_runtime::spawn_blocking(|| profile::clear_cache(&paths::profiles_dir(), &paths::thumbnails_dir()))
        .await
        .map_err(|error| AppError::new("io", error.to_string()))?
        .map_err(AppError::io)
}

#[tauri::command]
async fn move_user_mod(file: String, from: String, to: String, state: State<'_, AppState>) -> Result<UserModsView, AppError> {
    require_game_closed(&state)?;
    usermods::move_to(&paths::user_mods_dir(), &mod_scopes(&state.servers), &file, &from, &to).map_err(message_error("user_mods"))?;
    user_mods_view_async(&state).await
}

#[tauri::command]
async fn remove_user_mod(file: String, scope: String, state: State<'_, AppState>) -> Result<UserModsView, AppError> {
    require_game_closed(&state)?;
    usermods::remove(&paths::user_mods_dir(), &mod_scopes(&state.servers), &file, &scope).map_err(message_error("user_mods"))?;
    user_mods_view_async(&state).await
}

#[tauri::command]
async fn get_state(state: State<'_, AppState>) -> Result<AppView, AppError> {
    Ok(state.view())
}

#[tauri::command]
fn get_changelog(state: State<'_, AppState>) -> ChangelogView {
    ChangelogView {
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        updated_from: state.updated_from.lock().unwrap().clone(),
        entries: state.changelog.clone(),
    }
}

#[tauri::command]
fn mark_changelog_seen(state: State<'_, AppState>) -> Result<(), AppError> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    state.store(|settings| settings.last_seen_version = Some(current))?;
    *state.updated_from.lock().unwrap() = None;
    Ok(())
}

#[tauri::command]
async fn choose_game_folder(app: AppHandle, state: State<'_, AppState>) -> Result<AppView, AppError> {
    let Some(folder) = app.dialog().file().set_title("Папка с Vintage Story").blocking_pick_folder() else {
        return Ok(state.view());
    };
    let folder = folder.into_path().map_err(|error| AppError::new("io", error.to_string()))?;
    if !game::is_game_dir(&folder) {
        return Err(AppError::new(
            "not_game_dir",
            format!("В папке {} нет файлов Vintage Story", folder.display()),
        ));
    }
    state.store(|settings| settings.game_path = Some(folder.to_string_lossy().into_owned()))?;
    Ok(state.view())
}

#[tauri::command]
async fn select_server(id: String, proxy: Option<bool>, state: State<'_, AppState>) -> Result<AppView, AppError> {
    let server = state
        .servers
        .iter()
        .find(|server| server.id == id)
        .ok_or_else(|| AppError::new("unknown_server", "Такого сервера нет"))?;
    let allowed = has_access(server, &state.settings.lock().unwrap());
    if !allowed {
        return Err(AppError::new("no_access", "Нет доступа к этому серверу"));
    }
    let use_proxy = server.proxy_address.is_some().then(|| proxy.unwrap_or(false));
    state.store(|settings| {
        settings.selected_server = id;
        if let Some(value) = use_proxy {
            settings.use_proxy = value;
        }
    })?;
    Ok(state.view())
}

#[tauri::command]
async fn update_settings(patch: SettingsPatch, state: State<'_, AppState>) -> Result<AppView, AppError> {
    if patch.use_optimum == Some(true) {
        let game_dir = state
            .settings
            .lock()
            .unwrap()
            .game_path
            .as_deref()
            .map(PathBuf::from)
            .filter(|dir| game::is_game_dir(dir))
            .ok_or_else(|| AppError::new("no_game", "Сначала укажите папку с Vintage Story"))?;
        optimum::runtime_executable(&paths::optimum_dir(), &game_dir).map_err(message_error("optimum"))?;
    }
    state.store(|settings| {
        if let Some(value) = patch.minimize_on_launch {
            settings.minimize_on_launch = value;
        }
        if let Some(value) = patch.launch_args {
            settings.launch_args = value;
        }
        if let Some(value) = patch.embers {
            settings.embers = value;
        }
        if let Some(value) = patch.dotnet_perf {
            settings.dotnet_perf = value;
        }
        if let Some(value) = patch.use_optimum {
            settings.use_optimum = value;
        }
        if let Some(value) = patch.telemetry_consent {
            if matches!(value.as_str(), "allow" | "deny") {
                settings.telemetry_consent = Some(value);
            }
        }
    })?;
    Ok(state.view())
}

#[tauri::command]
async fn send_diagnostic_report(
    server_id: Option<String>,
    reason: String,
    note: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, AppError> {
    let settings = state.settings.lock().unwrap().clone();
    let server = server_id.unwrap_or_else(|| settings.selected_server.clone());
    let game_version = settings.game_path.as_deref().and_then(|p| state.game_version(p));
    let profile_dir = paths::profiles_dir().join(&server);
    let user_mods_dir = paths::user_mods_dir();
    let use_optimum = settings.use_optimum;
    let dotnet_perf = settings.dotnet_perf;

    tauri::async_runtime::spawn_blocking(move || {
        reports::send(&reports::ReportInput {
            server_id: &server,
            reason: if matches!(reason.as_str(), "auto" | "crash" | "manual") { &reason } else { "manual" },
            launcher_version: env!("CARGO_PKG_VERSION"),
            game_version: game_version.as_deref(),
            use_optimum,
            dotnet_perf,
            session_duration_sec: None,
            exit_success: None,
            note: note.as_deref(),
            profile_dir: &profile_dir,
            user_mods_dir: &user_mods_dir,
        })
    })
    .await
    .map_err(|error| AppError::new("report", error.to_string()))?
    .map_err(message_error("report"))
}

#[tauri::command]
async fn ping_servers(state: State<'_, AppState>) -> Result<Vec<PingView>, AppError> {
    let settings = state.settings.lock().unwrap().clone();
    let direct_settings = Settings { use_proxy: false, ..settings.clone() };
    let proxy_settings = Settings { use_proxy: true, ..settings };
    let targets: Vec<(String, String, Option<String>)> = state
        .servers
        .iter()
        .filter(|server| !resolved_address(server, &direct_settings).is_empty())
        .map(|server| {
            let proxy = server.proxy_address.as_ref().map(|_| resolved_address(server, &proxy_settings));
            (server.id.clone(), resolved_address(server, &direct_settings), proxy)
        })
        .collect();

    tauri::async_runtime::spawn_blocking(move || {
        thread::scope(|scope| {
            let jobs: Vec<_> = targets
                .iter()
                .map(|(id, direct, proxy)| {
                    let direct = scope.spawn(|| ping::measure(direct));
                    let proxy = scope.spawn(|| proxy.as_deref().and_then(ping::measure));
                    (id, direct, proxy)
                })
                .collect();
            jobs.into_iter()
                .map(|(id, direct, proxy)| PingView {
                    id: id.clone(),
                    direct: direct.join().unwrap_or(None),
                    proxy: proxy.join().unwrap_or(None),
                })
                .collect()
        })
    })
    .await
    .map_err(|error| AppError::new("ping", error.to_string()))
}

/// Идёт перед запуском. Сервер без архива и открытая игра просто пропускают обновление:
/// про открытую игру дальше скажет `launch`, а менять её файлы на ходу нельзя.
#[tauri::command]
async fn sync_mods(app: AppHandle, state: State<'_, AppState>) -> Result<mods::Summary, AppError> {
    let selected = state.settings.lock().unwrap().selected_server.clone();
    let server = state.servers.iter().find(|server| server.id == selected);
    let archive = server.and_then(|server| server.mods_archive.clone());
    let folder = server.and_then(|server| server.mods_folder.clone());
    let password = if server.is_some_and(|server| server.mods_password) {
        let saved = state.settings.lock().unwrap().server_passwords.get(&selected).cloned();
        if archive.is_some() && saved.is_none() {
            return Err(AppError::new("mods_password", "Не указан пароль сервера"));
        }
        saved
    } else {
        None
    };
    let Some(url) = archive else {
        return Ok(mods::Summary::default());
    };
    if state.running.lock().unwrap().is_some() || game::is_running() {
        return Ok(mods::Summary::default());
    }
    if state.syncing_mods.swap(true, Ordering::SeqCst) {
        return Err(AppError::new("mods_busy", "Моды уже обновляются"));
    }

    let profile = paths::profiles_dir().join(&selected);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut last = Instant::now();
        let mut emit = |progress: mods::Progress| {
            if progress.phase != "download" || last.elapsed().as_millis() >= 100 || progress.done == progress.total {
                last = Instant::now();
                let _ = app.emit("mods-progress", progress);
            }
        };
        mods::sync(&mods::HttpArchive { url, password }, &profile, &mut emit).or_else(|site_error| match folder {
            Some(id) => modsdrive::sync(&modsdrive::DriveFolder { id }, &profile, &mut emit)
                .map_err(|drive_error| format!("Сайт: {site_error}. Google Диск: {drive_error}")),
            None => Err(site_error),
        })
    })
    .await;
    state.syncing_mods.store(false, Ordering::SeqCst);
    result
        .map_err(|error| error.to_string())
        .and_then(|result| result)
        .map_err(|message| {
            let code = if message == mods::PASSWORD_REJECTED { "mods_password" } else { "mods_sync" };
            AppError::new(code, message)
        })
}

#[tauri::command]
async fn fetch_news() -> Result<news::NewsView, AppError> {
    tauri::async_runtime::spawn_blocking(|| news::latest(&paths::launcher_dir().join("news-cache.json")))
        .await
        .ok()
        .flatten()
        .ok_or_else(|| AppError::new("news_unavailable", "Не удалось загрузить новости"))
}

#[tauri::command]
async fn get_cached_site_data() -> Result<news::SiteCacheView, AppError> {
    tauri::async_runtime::spawn_blocking(|| news::read_cached(&paths::launcher_dir()))
        .await
        .map_err(|error| AppError::new("io", error.to_string()))
}

#[tauri::command]
async fn fetch_wiki_index() -> Result<serde_json::Value, AppError> {
    site_data(|| news::wiki_index(&paths::launcher_dir().join("wiki-index.json"))).await
}

#[tauri::command]
async fn fetch_wiki_page(slug: String) -> Result<serde_json::Value, AppError> {
    site_data(move || news::wiki_page(&slug)).await
}

#[tauri::command]
async fn fetch_rules() -> Result<String, AppError> {
    site_data(|| news::rules_page(&paths::launcher_dir().join("rules-cache.html"))).await
}

#[tauri::command]
async fn fetch_server_mods() -> Result<news::ModsCatalogView, AppError> {
    tauri::async_runtime::spawn_blocking(|| news::mods_catalog(&paths::launcher_dir().join("mods-catalog.html")))
        .await
        .ok()
        .flatten()
        .ok_or_else(|| AppError::new("site_unavailable", "Не удалось загрузить каталог модов сервера"))
}

async fn site_data<T: Send + 'static>(load: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(load)
        .await
        .map_err(|error| error.to_string())
        .and_then(|result| result)
        .map_err(|message| AppError::new("site_unavailable", message))
}

#[tauri::command]
async fn fetch_article(id: u32) -> Result<serde_json::Value, AppError> {
    tauri::async_runtime::spawn_blocking(move || news::article(id))
        .await
        .map_err(|error| error.to_string())
        .and_then(|result| result)
        .map_err(|message| AppError::new("article_unavailable", message))
}

#[tauri::command]
async fn server_status(state: State<'_, AppState>) -> Result<Vec<StatusView>, AppError> {
    let settings = Settings { use_proxy: false, ..state.settings.lock().unwrap().clone() };
    let targets: Vec<(String, String, bool)> = state
        .servers
        .iter()
        .map(|server| (server.id.clone(), resolved_address(server, &settings), server.listed))
        .filter(|(_, address, _)| !address.is_empty())
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        // Мастер-список и прямые TCP-пробы незарегистрированных серверов идут параллельно.
        let need_list = targets.iter().any(|(_, _, listed)| *listed);
        thread::scope(|scope| {
            let list_job = need_list.then(|| scope.spawn(|| status::fetch().ok()));
            let probe_jobs: Vec<_> = targets
                .iter()
                .map(|(id, address, listed)| {
                    let probe = (!*listed).then(|| {
                        let addr = address.clone();
                        scope.spawn(move || status::probe(&addr))
                    });
                    (id.as_str(), address.as_str(), *listed, probe)
                })
                .collect();

            let list = list_job.and_then(|h| h.join().ok().flatten());
            probe_jobs
                .into_iter()
                .filter_map(|(id, address, listed, probe)| {
                    if !listed {
                        let online = probe.and_then(|h| h.join().ok()).unwrap_or(false);
                        return Some(StatusView { online, id: id.to_string(), players: None, max: None });
                    }
                    let online = list.as_ref()?.find(address);
                    Some(StatusView {
                        id: id.to_string(),
                        online: online.is_some(),
                        players: online.map(|o| o.players),
                        max: online.map(|o| o.max),
                    })
                })
                .collect()
        })
    })
    .await
    .map_err(|error| AppError::new("status", error.to_string()))
}

#[tauri::command]
async fn map_embed_url() -> Result<Option<String>, AppError> {
    site_data(news::map_embed_url).await
}

#[tauri::command]
async fn cosmetics_embed_url() -> Result<Option<String>, AppError> {
    site_data(news::cosmetics_embed_url).await
}

#[tauri::command]
async fn open_map(app: AppHandle) -> Result<(), AppError> {
    siteview::open_map(&app).map_err(message_error("site_window"))
}

#[tauri::command]
fn open_url(url: String, app: AppHandle) -> Result<(), AppError> {
    if !news::is_web_url(&url) {
        return Err(AppError::new("bad_url", "Такую ссылку открыть нельзя"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| AppError::new("open_failed", error.to_string()))
}

#[tauri::command]
async fn set_server_password(id: String, password: String, state: State<'_, AppState>) -> Result<AppView, AppError> {
    state.store(|settings| {
        if password.is_empty() {
            settings.server_passwords.remove(&id);
        } else {
            settings.server_passwords.insert(id, password);
        }
    })?;
    Ok(state.view())
}

#[tauri::command]
async fn launch(app: AppHandle, state: State<'_, AppState>) -> Result<AppView, AppError> {
    let settings = state.settings.lock().unwrap().clone();
    let server = state
        .servers
        .iter()
        .find(|server| server.id == settings.selected_server)
        .cloned()
        .ok_or_else(|| AppError::new("unknown_server", "Сервер не выбран"))?;
    if !has_access(&server, &settings) {
        return Err(AppError::new("no_access", "Нет доступа к этому серверу"));
    }
    let address = resolved_address(&server, &settings);
    if address.is_empty() {
        return Err(AppError::new("no_address", "Адрес сервера пока не задан"));
    }
    let game_dir = settings
        .game_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|dir| game::is_game_dir(dir))
        .ok_or_else(|| AppError::new("no_game", "Укажите папку с игрой"))?;
    if state.running.lock().unwrap().is_some() || game::is_running() {
        return Err(AppError::new("game_running", "Игра уже открыта"));
    }

    let profile = paths::profiles_dir().join(&server.id);
    prepare_profile(&state.servers, &server.id, profile::settings_file(&game_dir)).map_err(AppError::io)?;

    let logs = profile.join("Logs");
    fs::create_dir_all(&logs).map_err(AppError::io)?;
    let output_path = logs.join("launcher-game-output.log");
    let output = fs::File::create(&output_path).map_err(AppError::io)?;
    let errors = output.try_clone().map_err(AppError::io)?;

    let (run_dir, executable) = if settings.use_optimum {
        optimum::runtime_executable(&paths::optimum_dir(), &game_dir).map_err(message_error("optimum"))?
    } else {
        (game_dir.clone(), game_dir.join(game::EXECUTABLE))
    };

    let mut command = Command::new(&executable);
    // Игра ищет относительный Mods в рабочей папке, как и в run.sh.
    command
        .current_dir(&run_dir)
        .arg("--dataPath")
        .arg(&profile)
        .arg("--connect")
        .arg(&address)
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(errors);
    if let Some(password) = settings.server_passwords.get(&server.id) {
        command.arg("--pw").arg(password);
    }
    command.args(settings.launch_args.split_whitespace());
    if settings.dotnet_perf {
        for (key, value) in game::dotnet_perf_env() {
            command.env(key, value);
        }
    }
    for (key, value) in game::discrete_gpu_env() {
        command.env(key, value);
    }
    let fonts = run_dir.join("fonts.conf");
    let fonts = if fonts.is_file() { fonts } else { game_dir.join("fonts.conf") };
    if cfg!(target_os = "linux") && fonts.is_file() {
        command.env("FONTCONFIG_FILE", fonts);
    }

    let mut child = command
        .spawn()
        .map_err(|error| AppError::new("spawn_failed", format!("Не удалось запустить игру: {error}")))?;
    *state.running.lock().unwrap() = Some(server.id.clone());

    let window = app.get_webview_window("main");
    if settings.minimize_on_launch {
        if let Some(window) = &window {
            let _ = window.minimize();
        }
    }

    let started = Instant::now();
    let watcher = app.clone();
    let main_log = logs.join("client-main.log");
    let report_profile = profile.clone();
    let report_user_mods = paths::user_mods_dir();
    let report_game_version = game::detect_version_fast(&game_dir);
    let report_optimum = settings.use_optimum;
    let report_dotnet = settings.dotnet_perf;
    thread::spawn(move || {
        let success = child.wait().map(|status| status.success()).unwrap_or(false);
        let duration_sec = started.elapsed().as_secs();
        let consent = {
            let st = watcher.state::<AppState>();
            *st.running.lock().unwrap() = None;
            let val = st.settings.lock().unwrap().telemetry_consent.clone();
            val
        };
        if let Some(window) = &window {
            let _ = window.unminimize();
        }
        let log = if duration_sec < QUICK_EXIT_SECONDS { output_path } else { main_log };
        let server_id = server.id;
        let _ = watcher.emit(
            "game-exited",
            GameExited { server: server_id.clone(), success, log_path: log.to_string_lossy().into_owned() },
        );
        // Если игрок дал согласие — тихо отправляем диагностику после сессии на Креативе (или при вылете на любом сервере).
        if consent.as_deref() == Some("allow") && ((server_id == "creative" && duration_sec >= 5) || !success) {
            let reason = if success { "auto" } else { "crash" };
            let _ = reports::send(&reports::ReportInput {
                server_id: &server_id,
                reason,
                launcher_version: env!("CARGO_PKG_VERSION"),
                game_version: report_game_version.as_deref(),
                use_optimum: report_optimum,
                dotnet_perf: report_dotnet,
                session_duration_sec: Some(duration_sec),
                exit_success: Some(success),
                note: None,
                profile_dir: &report_profile,
                user_mods_dir: &report_user_mods,
            });
        }
    });

    Ok(state.view())
}

#[tauri::command]
async fn force_close_game() -> Result<(), AppError> {
    let closed = tauri::async_runtime::spawn_blocking(game::force_close)
        .await
        .map_err(|error| AppError::new("force_close", error.to_string()))?;
    if closed {
        Ok(())
    } else {
        Err(AppError::new("force_close", "Не удалось закрыть игру. Закройте её через диспетчер задач"))
    }
}

// 20 января 2027, 00:00 МСК. Одна граница для ярлыка до показа окна и таймера в WebView.
const NEW_YEAR_END_MS: u64 = 1_800_392_400_000;

#[tauri::command]
async fn set_seasonal_icon(window: tauri::WebviewWindow, winter: bool) -> Result<(), String> {
    // На Wayland set_icon не меняет значок в панели задач. Обновляем и ярлык при смене сезона.
    desktop::register(winter);
    let icon = if winter {
        tauri::include_image!("../src/assets/icon-winter.png")
    } else {
        window.app_handle().default_window_icon().ok_or("Нет значка приложения")?.clone()
    };
    window.set_icon(icon).map_err(|e| e.to_string())
}

fn main() {
    let end = std::time::UNIX_EPOCH + std::time::Duration::from_millis(NEW_YEAR_END_MS);
    desktop::register(std::time::SystemTime::now() < end);
    let servers: Vec<ServerConfig> = serde_json::from_str(SERVERS).expect("servers.json собран вместе с лаунчером");
    let changelog: Vec<ChangelogEntry> = serde_json::from_str(CHANGELOG).expect("changelog.json собран вместе с лаунчером");
    let settings_path = paths::settings_file();
    let had_settings = settings_path.exists();
    let mut settings = Settings::load(&settings_path);
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let updated_from = if had_settings {
        match settings.last_seen_version.as_deref() {
            Some(prev) if prev == current_version => None,
            Some(prev) => Some(prev.to_string()),
            None => Some(String::new()),
        }
    } else {
        settings.last_seen_version = Some(current_version);
        let _ = settings.save(&settings_path);
        None
    };
    settings.selected_server = usable_server(&servers, &settings);
    let known = settings.game_path.as_deref().is_some_and(|dir| game::is_game_dir(Path::new(dir)));
    if !known {
        settings.game_path = game::find_installed().map(|dir| dir.to_string_lossy().into_owned());
    }

    tauri::Builder::default()
        .append_invoke_initialization_script(format!(";window.__ALEGACY_NEW_YEAR_END_MS__ = {NEW_YEAR_END_MS};"))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState {
            settings: Mutex::new(settings),
            servers,
            changelog,
            updated_from: Mutex::new(updated_from),
            checking_update: AtomicBool::new(false),
            update_status: Mutex::new(updates::UpdateStatus::idle()),
            ready_update: Mutex::new(None),
            running: Mutex::new(None),
            version: Mutex::new(None),
            syncing_mods: AtomicBool::new(false),
            installing_optimum: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            get_changelog,
            mark_changelog_seen,
            set_seasonal_icon,
            choose_game_folder,
            select_server,
            update_settings,
            ping_servers,
            server_status,
            map_embed_url,
            cosmetics_embed_url,
            open_map,
            get_update_state,
            check_update,
            install_update,
            list_screenshots,
            screenshot_thumbnail,
            delete_screenshot,
            open_screenshots_folder,
            get_client_settings,
            set_client_setting,
            list_user_mods,
            install_optional_mod,
            get_optimum_status,
            install_optimum,
            set_optimum_enabled,
            remove_optimum,
            open_logs_folder,
            clear_cache,
            force_close_game,
            add_user_mod,
            move_user_mod,
            remove_user_mod,
            sync_mods,
            get_cached_site_data,
            fetch_news,
            fetch_article,
            fetch_wiki_index,
            fetch_wiki_page,
            fetch_rules,
            fetch_server_mods,
            open_url,
            set_server_password,
            send_diagnostic_report,
            launch
        ])
        // Окно карты не должно держать лаунчер открытым после закрытия главного окна.
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .run(tauri::generate_context!())
        .expect("не удалось запустить лаунчер");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changelog_json_is_valid_and_non_empty() {
        let entries: Vec<ChangelogEntry> = serde_json::from_str(CHANGELOG).unwrap();
        assert!(!entries.is_empty());
        assert!(entries.iter().all(|e| !e.version.is_empty() && !e.title.is_empty() && !e.items.is_empty()));
    }

    fn servers() -> Vec<ServerConfig> {
        serde_json::from_str(SERVERS).unwrap()
    }

    #[test]
    fn proxy_changes_address_only_for_server_that_has_one() {
        let servers = servers();
        let (main, test) = (&servers[0], &servers[1]);
        let mut settings = Settings::default();
        assert_eq!(resolved_address(main, &settings), "5.231.108.228");

        settings.use_proxy = true;
        assert_eq!(resolved_address(main, &settings), "185.180.230.242");
        assert_eq!(resolved_address(test, &settings), test.address);

        settings.server_addresses.insert("main".into(), "127.0.0.1:1".into());
        assert_eq!(resolved_address(main, &settings), "127.0.0.1:1");
    }

    #[test]
    fn locked_selection_falls_back_to_open_server() {
        let mut settings = Settings { selected_server: "test".into(), ..Settings::default() };
        settings.server_access.insert("test".into(), false);
        assert_eq!(usable_server(&servers(), &settings), "main");
    }

    #[test]
    fn allowed_selection_is_kept() {
        let settings = Settings { selected_server: "test".into(), ..Settings::default() };
        assert_eq!(usable_server(&servers(), &settings), "test");
    }

    #[test]
    fn unknown_selection_falls_back() {
        let settings = Settings { selected_server: "removed".into(), ..Settings::default() };
        assert_eq!(usable_server(&servers(), &settings), "main");
    }
}
