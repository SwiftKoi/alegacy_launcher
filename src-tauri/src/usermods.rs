//! Свои моды игрока. Лежат вне `Mods` профиля, поэтому обновление сборки сервера их не трогает:
//! `all` подключается ко всем серверам, папка с именем сервера только к нему.

use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::UNIX_EPOCH,
};

use crate::mods::is_safe_name;

pub const ALL: &str = "all";
const MAX_MODINFO: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub side: String,
    pub required_on_server: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserMod {
    pub file: String,
    pub scope: String,
    pub info: Option<ModInfo>,
    /// Такой мод уже есть в сборке сервера: игра возьмёт версию сервера.
    pub in_server_build: bool,
}

fn text(fields: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    fields.get(key)?.as_str().map(str::to_owned)
}

fn parse_modinfo(raw: &str, fallback_id: &str) -> Result<ModInfo, String> {
    // У игры нестрогий разбор: без учёта регистра, с комментариями и лишними запятыми.
    let value: Value = json5::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_| "Не удалось прочитать modinfo.json".to_string())?;
    let fields: serde_json::Map<String, Value> =
        value.as_object().ok_or("Не удалось прочитать modinfo.json")?.iter().map(|(key, value)| (key.to_lowercase(), value.clone())).collect();
    Ok(ModInfo {
        mod_id: text(&fields, "modid").unwrap_or_else(|| fallback_id.to_lowercase()),
        name: text(&fields, "name").unwrap_or_else(|| fallback_id.to_owned()),
        version: text(&fields, "version").unwrap_or_default(),
        side: text(&fields, "side").unwrap_or_else(|| "universal".into()).to_lowercase(),
        required_on_server: fields.get("requiredonserver").and_then(Value::as_bool).unwrap_or(true),
    })
}

pub fn read_info(path: &Path) -> Result<ModInfo, String> {
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "Это не архив мода".to_string())?;
    let index = (0..archive.len())
        .find(|&index| archive.name_for_index(index).is_some_and(|name| name.eq_ignore_ascii_case("modinfo.json")))
        .ok_or("В архиве нет modinfo.json, это не мод Vintage Story")?;
    let entry = archive.by_index(index).map_err(|error| error.to_string())?;
    let mut raw = String::new();
    entry.take(MAX_MODINFO).read_to_string(&mut raw).map_err(|_| "Не удалось прочитать modinfo.json".to_string())?;
    let stem = path.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    parse_modinfo(&raw, &stem)
}

/// Папки, которые подключаются к этому серверу.
pub fn paths_for(root: &Path, server: &str) -> [PathBuf; 2] {
    [root.join(ALL), root.join(server)]
}

fn zip_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.metadata().is_ok_and(|meta| meta.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| is_safe_name(name))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

fn cached_mod_id(path: &Path) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<(PathBuf, u64, u128), Option<String>>>> = OnceLock::new();
    let meta = fs::metadata(path).ok()?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let key = (path.to_path_buf(), meta.len(), mtime);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().unwrap().get(&key) {
        return hit.clone();
    }
    let id = read_info(path).ok().map(|info| info.mod_id.to_lowercase());
    cache.lock().unwrap().insert(key, id.clone());
    id
}

/// `builds` это пары «сервер и папка его сборки»: по ним видно, не дублирует ли мод игрока мод сервера.
pub fn list(root: &Path, scopes: &[String], builds: &[(String, PathBuf)]) -> Vec<UserMod> {
    let mut user_files = Vec::new();
    for scope in scopes {
        for file in zip_files(&root.join(scope)) {
            user_files.push((scope.clone(), file));
        }
    }
    // Когда своих модов нет, не открываем сотни ZIP-архивов серверных сборок впустую.
    if user_files.is_empty() {
        return Vec::new();
    }

    let server_ids: Vec<(&str, HashSet<String>)> = builds
        .iter()
        .map(|(server, dir)| {
            let ids = zip_files(dir).iter().filter_map(|name| cached_mod_id(&dir.join(name))).collect();
            (server.as_str(), ids)
        })
        .collect();

    let mut mods = Vec::with_capacity(user_files.len());
    for (scope, file) in user_files {
        let info = read_info(&root.join(&scope).join(&file)).ok();
        let in_server_build = info.as_ref().is_some_and(|info| {
            let id = info.mod_id.to_lowercase();
            server_ids.iter().any(|(server, ids)| (scope == ALL || scope == *server) && ids.contains(&id))
        });
        mods.push(UserMod { file, scope, info, in_server_build });
    }
    mods
}

fn check_installable(info: &ModInfo) -> Result<(), String> {
    if info.side == "server" {
        return Err(format!("{} работает только на сервере, у игрока он не нужен", info.name));
    }
    // Без такого же мода на сервере игра всё равно отключит его при входе.
    if info.side == "universal" && info.required_on_server {
        return Err(format!("{} должен стоять и на сервере, отдельно у игрока он работать не будет", info.name));
    }
    Ok(())
}

/// Копирует мод в общую папку. Новая версия заменяет прошлую с тем же `modid`, где бы та ни лежала.
pub fn add(root: &Path, scopes: &[String], source: &Path) -> Result<ModInfo, String> {
    let io_error = |error: io::Error| error.to_string();
    let name = source.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    if !is_safe_name(&name) {
        return Err("Нужен файл мода в формате .zip".into());
    }
    let info = read_info(source)?;
    check_installable(&info)?;

    let mut scope = ALL.to_string();
    let mut replaced = Vec::new();
    for candidate in scopes {
        for file in zip_files(&root.join(candidate)) {
            let path = root.join(candidate).join(&file);
            if read_info(&path).is_ok_and(|old| old.mod_id.eq_ignore_ascii_case(&info.mod_id)) {
                scope.clone_from(candidate);
                replaced.push(path);
            }
        }
    }

    let dir = root.join(&scope);
    fs::create_dir_all(&dir).map_err(io_error)?;
    let temp = dir.join(format!("{name}.part"));
    fs::copy(source, &temp).map_err(io_error)?;
    for path in &replaced {
        if *path != dir.join(&name) {
            fs::remove_file(path).map_err(io_error)?;
        }
    }
    fs::rename(&temp, dir.join(&name)).map_err(io_error)?;
    Ok(info)
}

fn located(root: &Path, scopes: &[String], scope: &str, file: &str) -> Result<PathBuf, String> {
    if !is_safe_name(file) || !scopes.iter().any(|known| known == scope) {
        return Err("Такого мода нет".into());
    }
    Ok(root.join(scope).join(file))
}

pub fn move_to(root: &Path, scopes: &[String], file: &str, from: &str, to: &str) -> Result<(), String> {
    let source = located(root, scopes, from, file)?;
    let target = located(root, scopes, to, file)?;
    if source == target {
        return Ok(());
    }
    if target.exists() {
        return Err("В этой папке уже есть мод с таким именем файла".into());
    }
    fs::create_dir_all(root.join(to)).map_err(|error| error.to_string())?;
    fs::rename(source, target).map_err(|error| error.to_string())
}

pub fn remove(root: &Path, scopes: &[String], file: &str, scope: &str) -> Result<(), String> {
    fs::remove_file(located(root, scopes, scope, file)?).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::{tempdir, TempDir};

    fn scopes() -> Vec<String> {
        vec![ALL.into(), "main".into(), "test".into()]
    }

    fn make_mod(dir: &Path, file: &str, modinfo: &str) -> PathBuf {
        let path = dir.join(file);
        let mut archive = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        archive.start_file("modinfo.json", zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(modinfo.as_bytes()).unwrap();
        archive.finish().unwrap();
        path
    }

    fn setup() -> (TempDir, PathBuf, PathBuf) {
        let dir = tempdir().unwrap();
        let root = dir.path().join("user-mods");
        let downloads = dir.path().join("downloads");
        fs::create_dir_all(&downloads).unwrap();
        (dir, root, downloads)
    }

    const CLIENT: &str = r#"{ "type": "code", "modid": "minimap", "name": "Мини-карта", "version": "1.0.0", "side": "Client" }"#;

    #[test]
    fn reads_lenient_modinfo_like_the_game() {
        let info = parse_modinfo("\u{feff}{ // comment\n ModID: 'abc', Name: \"A\", Version: '1.2', Side: 'CLIENT', RequiredOnServer: false, }", "x").unwrap();
        assert_eq!(info.mod_id, "abc");
        assert_eq!(info.side, "client");
        assert!(!info.required_on_server);
    }

    #[test]
    fn defaults_match_the_game() {
        let info = parse_modinfo("{ }", "MyMod_1.0").unwrap();
        assert_eq!(info.side, "universal");
        assert!(info.required_on_server);
    }

    #[test]
    fn adds_client_mod_to_all_servers() {
        let (_dir, root, downloads) = setup();
        let source = make_mod(&downloads, "minimap_1.0.zip", CLIENT);

        assert_eq!(add(&root, &scopes(), &source).unwrap().mod_id, "minimap");

        let mods = list(&root, &scopes(), &[]);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].scope, ALL);
        assert!(source.exists(), "исходный файл остаётся");
    }

    #[test]
    fn server_only_mod_is_refused() {
        let (_dir, root, downloads) = setup();
        let source = make_mod(&downloads, "admin.zip", r#"{ "modid": "admin", "name": "Админка", "side": "Server" }"#);
        assert!(add(&root, &scopes(), &source).is_err());
        assert!(list(&root, &scopes(), &[]).is_empty());
    }

    #[test]
    fn universal_mod_needs_explicit_permission_to_run_without_server() {
        let (_dir, root, downloads) = setup();
        let required = make_mod(&downloads, "content.zip", r#"{ "modid": "content", "name": "Контент" }"#);
        assert!(add(&root, &scopes(), &required).is_err());
        let optional = make_mod(&downloads, "tweak.zip", r#"{ "modid": "tweak", "name": "Твик", "requiredOnServer": false }"#);
        assert!(add(&root, &scopes(), &optional).is_ok());
    }

    #[test]
    fn not_a_mod_is_refused() {
        let (_dir, root, downloads) = setup();
        let plain = downloads.join("photo.zip");
        fs::write(&plain, b"not a zip").unwrap();
        assert!(add(&root, &scopes(), &plain).is_err());
        assert!(add(&root, &scopes(), &downloads.join("mod.dll")).is_err());
    }

    #[test]
    fn new_version_replaces_old_and_keeps_its_scope() {
        let (_dir, root, downloads) = setup();
        add(&root, &scopes(), &make_mod(&downloads, "minimap_1.0.zip", CLIENT)).unwrap();
        move_to(&root, &scopes(), "minimap_1.0.zip", ALL, "test").unwrap();

        add(&root, &scopes(), &make_mod(&downloads, "minimap_2.0.zip", CLIENT)).unwrap();

        let mods = list(&root, &scopes(), &[]);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].file, "minimap_2.0.zip");
        assert_eq!(mods[0].scope, "test");
    }

    #[test]
    fn moving_between_servers_only_changes_folder() {
        let (_dir, root, downloads) = setup();
        add(&root, &scopes(), &make_mod(&downloads, "minimap.zip", CLIENT)).unwrap();

        move_to(&root, &scopes(), "minimap.zip", ALL, "main").unwrap();
        assert!(root.join("main/minimap.zip").exists());
        assert!(!root.join("all/minimap.zip").exists());

        remove(&root, &scopes(), "minimap.zip", "main").unwrap();
        assert!(list(&root, &scopes(), &[]).is_empty());
    }

    #[test]
    fn page_cannot_escape_the_folder() {
        let (_dir, root, _downloads) = setup();
        assert!(remove(&root, &scopes(), "../../secret.zip", ALL).is_err());
        assert!(remove(&root, &scopes(), "a.zip", "../..").is_err());
        assert!(move_to(&root, &scopes(), "a.zip", ALL, "../..").is_err());
    }

    #[test]
    fn duplicate_of_server_mod_is_marked_only_for_that_server() {
        let (dir, root, downloads) = setup();
        let build = dir.path().join("build");
        fs::create_dir_all(&build).unwrap();
        make_mod(&build, "server_minimap.zip", CLIENT);
        let builds = [("main".to_string(), build)];
        add(&root, &scopes(), &make_mod(&downloads, "minimap.zip", CLIENT)).unwrap();

        assert!(list(&root, &scopes(), &builds)[0].in_server_build);

        move_to(&root, &scopes(), "minimap.zip", ALL, "test").unwrap();
        assert!(!list(&root, &scopes(), &builds)[0].in_server_build);
    }

    #[test]
    fn folders_for_server_include_shared_one() {
        let root = Path::new("/mods");
        assert_eq!(paths_for(root, "test"), [root.join("all"), root.join("test")]);
    }
}
