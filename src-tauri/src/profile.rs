use serde_json::{json, Map, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::paths;

const SETTINGS_FILE: &str = "clientsettings.json";
const AUTH_KEYS: [&str; 7] = [
    "sessionkey",
    "sessionsignature",
    "playeruid",
    "playername",
    "mptoken",
    "useremail",
    "entitlements",
];

fn read_settings(dir: &Path) -> Option<Value> {
    let value: Value = serde_json::from_slice(&fs::read(dir.join(SETTINGS_FILE)).ok()?).ok()?;
    value.is_object().then_some(value)
}

fn string_setting<'a>(settings: &'a Value, key: &str) -> Option<&'a str> {
    settings["stringSettings"][key].as_str().filter(|s| !s.is_empty())
}

/// Те же условия, что у игры: без подписи и UID она всё равно попросит войти.
fn has_login(settings: &Value) -> bool {
    ["sessionkey", "sessionsignature", "playeruid"]
        .iter()
        .all(|key| string_setting(settings, key).is_some())
}

fn section<'a>(settings: &'a mut Value, name: &str) -> &'a mut Map<String, Value> {
    let root = settings.as_object_mut().expect("настройки проверены как объект");
    let slot = root.entry(name).or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    slot.as_object_mut().expect("секция только что стала объектом")
}

/// Самый свежий вход среди обычной папки игры и профилей: выход в одном месте и новый вход в другом не ломают остальные.
fn newest_login(dirs: &[PathBuf]) -> Option<(PathBuf, Value)> {
    let mut best: Option<(SystemTime, PathBuf, Value)> = None;
    for dir in dirs {
        let Some(settings) = read_settings(dir).filter(has_login) else {
            continue;
        };
        let modified = fs::metadata(dir.join(SETTINGS_FILE))
            .and_then(|meta| meta.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(time, _, _)| modified > *time) {
            best = Some((modified, dir.clone(), settings));
        }
    }
    best.map(|(_, dir, settings)| (dir, settings))
}

fn copy_login(from: &Value, to: &mut Value) {
    let target = section(to, "stringSettings");
    for key in AUTH_KEYS {
        match from["stringSettings"][key].as_str() {
            Some(value) => target.insert(key.into(), value.into()),
            None => target.remove(key),
        };
    }
}

/// Готовит папку данных сервера. Настройки копируются один раз при создании, вход обновляется при каждом запуске.
///
/// `modPaths` заменяем всегда: в обычных настройках там абсолютный путь к старой папке модов,
/// и профиль загрузил бы чужие моды. Относительный `Mods` игра ищет в своей папке, там только её ядро.
pub fn prepare(profile: &Path, game_data: Option<&Path>, other_profiles: &[PathBuf], user_mods: &[PathBuf]) -> io::Result<()> {
    fs::create_dir_all(profile.join("Mods"))?;

    let mut settings = match read_settings(profile) {
        Some(existing) => existing,
        None => {
            let mut seed = game_data.and_then(read_settings).unwrap_or_else(|| json!({}));
            section(&mut seed, "stringListSettings").insert("disabledMods".into(), json!([]));
            seed
        }
    };
    let mods = profile.join("Mods").to_string_lossy().into_owned();
    let mut mod_paths = vec!["Mods".to_string(), mods];
    for dir in user_mods {
        fs::create_dir_all(dir)?;
        mod_paths.push(dir.to_string_lossy().into_owned());
    }
    section(&mut settings, "stringListSettings").insert("modPaths".into(), json!(mod_paths));

    let mut sources: Vec<PathBuf> = game_data.map(Path::to_path_buf).into_iter().collect();
    sources.extend(other_profiles.iter().cloned());
    sources.push(profile.to_path_buf());
    if let Some((source, login)) = newest_login(&sources) {
        if source != profile {
            copy_login(&login, &mut settings);
        }
    }

    let bytes = serde_json::to_vec_pretty(&settings).map_err(io::Error::other)?;
    paths::write_private(&profile.join(SETTINGS_FILE), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;

    fn write(dir: &Path, value: Value) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(SETTINGS_FILE), serde_json::to_vec(&value).unwrap()).unwrap();
    }

    fn touch(dir: &Path, seconds: u64) {
        let file = fs::File::options().write(true).open(dir.join(SETTINGS_FILE)).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
    }

    fn logged_in(key: &str) -> Value {
        json!({
            "keyMapping": { "walk": 1 },
            "stringSettings": {
                "sessionkey": key, "sessionsignature": "sig", "playeruid": "uid",
                "playername": "Player", "mptoken": "mp", "language": "ru"
            },
            "stringListSettings": {
                "modPaths": ["Mods", "/old/VintagestoryData/Mods"],
                "disabledMods": ["somemod@1.0.0"],
                "multiplayerservers": ["a"]
            }
        })
    }

    #[test]
    fn new_profile_keeps_settings_but_not_foreign_mods() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("test");
        write(&game, logged_in("key"));

        prepare(&profile, Some(&game), &[], &[]).unwrap();

        let result = read_settings(&profile).unwrap();
        assert_eq!(result["keyMapping"]["walk"], 1);
        assert_eq!(result["stringSettings"]["language"], "ru");
        assert_eq!(result["stringSettings"]["sessionkey"], "key");
        assert_eq!(result["stringListSettings"]["disabledMods"], json!([]));
        assert_eq!(
            result["stringListSettings"]["modPaths"],
            json!(["Mods", profile.join("Mods").to_string_lossy()])
        );
        assert!(profile.join("Mods").is_dir());
    }

    #[test]
    fn source_settings_are_not_changed() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        write(&game, logged_in("key"));
        let before = fs::read(game.join(SETTINGS_FILE)).unwrap();

        prepare(&root.path().join("test"), Some(&game), &[], &[]).unwrap();

        assert_eq!(fs::read(game.join(SETTINGS_FILE)).unwrap(), before);
    }

    #[test]
    fn missing_game_data_gives_empty_profile_without_login() {
        let root = tempdir().unwrap();
        let profile = root.path().join("test");

        prepare(&profile, None, &[], &[]).unwrap();

        assert!(!has_login(&read_settings(&profile).unwrap()));
    }

    #[test]
    fn newer_login_replaces_only_login_keys() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("test");
        write(&game, logged_in("new"));
        let mut own = logged_in("old");
        own["stringSettings"]["language"] = json!("en");
        write(&profile, own);
        touch(&profile, 100);
        touch(&game, 200);

        prepare(&profile, Some(&game), &[], &[]).unwrap();

        let result = read_settings(&profile).unwrap();
        assert_eq!(result["stringSettings"]["sessionkey"], "new");
        assert_eq!(result["stringSettings"]["language"], "en");
    }

    #[test]
    fn profile_keeps_own_newer_login() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("test");
        write(&game, logged_in("stale"));
        write(&profile, logged_in("fresh"));
        touch(&game, 100);
        touch(&profile, 200);

        prepare(&profile, Some(&game), &[], &[]).unwrap();

        assert_eq!(read_settings(&profile).unwrap()["stringSettings"]["sessionkey"], "fresh");
    }

    #[test]
    fn login_from_another_profile_is_shared() {
        let root = tempdir().unwrap();
        let main = root.path().join("main");
        let test = root.path().join("test");
        write(&main, logged_in("from-main"));

        prepare(&test, None, std::slice::from_ref(&main), &[]).unwrap();

        assert_eq!(read_settings(&test).unwrap()["stringSettings"]["sessionkey"], "from-main");
    }

    #[test]
    fn logout_elsewhere_keeps_profile_login() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("test");
        write(&game, json!({ "stringSettings": { "sessionkey": "" } }));
        write(&profile, logged_in("kept"));
        touch(&profile, 100);
        touch(&game, 200);

        prepare(&profile, Some(&game), &[], &[]).unwrap();

        assert_eq!(read_settings(&profile).unwrap()["stringSettings"]["sessionkey"], "kept");
    }

    #[test]
    fn broken_game_settings_do_not_fail() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(SETTINGS_FILE), b"{ broken").unwrap();

        prepare(&root.path().join("test"), Some(&game), &[], &[]).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn profile_settings_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempdir().unwrap();
        let profile = root.path().join("test");

        prepare(&profile, None, &[], &[]).unwrap();

        let mode = fs::metadata(profile.join(SETTINGS_FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn player_mod_folders_are_added_after_server_build() {
        let root = tempdir().unwrap();
        let profile = root.path().join("test");
        let extra = [root.path().join("user/all"), root.path().join("user/test")];

        prepare(&profile, None, &[], &extra).unwrap();

        let saved: Value = serde_json::from_slice(&fs::read(profile.join("clientsettings.json")).unwrap()).unwrap();
        let paths = saved["stringListSettings"]["modPaths"].as_array().unwrap();
        assert_eq!(paths.len(), 4);
        assert_eq!(paths[3], json!(extra[1].to_string_lossy()));
        assert!(extra[0].is_dir());
    }
}
