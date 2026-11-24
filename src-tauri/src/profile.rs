use serde_json::{json, Map, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::paths;

pub const OFFICIAL_SETTINGS: &str = "clientsettings.json";
const FPLAY_SETTINGS: &str = "fplayclientsettings.json";
const AUTH_KEYS: [&str; 7] = [
    "sessionkey",
    "sessionsignature",
    "playeruid",
    "playername",
    "mptoken",
    "useremail",
    "entitlements",
];

/// Сборка с fplay.org хранит настройки в своём файле и входит через свой сервер. Имя файла зашито в её библиотеке.
pub fn settings_file(game_dir: &Path) -> &'static str {
    let needle: Vec<u8> = FPLAY_SETTINGS.encode_utf16().flat_map(u16::to_le_bytes).collect();
    match fs::read(game_dir.join("VintagestoryLib.dll")) {
        Ok(library) if library.windows(needle.len()).any(|part| part == needle) => FPLAY_SETTINGS,
        _ => OFFICIAL_SETTINGS,
    }
}

fn read_settings(dir: &Path, file: &str) -> Option<Value> {
    let raw = fs::read(dir.join(file)).ok()?;
    let bytes = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw);
    let value: Value = serde_json::from_slice(bytes).ok()?;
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
fn newest_login(dirs: &[PathBuf], file: &str) -> Option<(PathBuf, Value)> {
    let mut best: Option<(SystemTime, PathBuf, Value)> = None;
    for dir in dirs {
        let Some(settings) = read_settings(dir, file).filter(has_login) else {
            continue;
        };
        let modified = fs::metadata(dir.join(file))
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

fn is_dir_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) || fs::read_link(path).is_ok()
}

#[cfg(unix)]
fn link_dir(link: &Path, target: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn link_dir(link: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = Command::new("cmd")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("mklink /J failed"))
    }
}

/// Переносит файлы карт из `from` в `to`: недостающие копирует, а если файл в `from` больше,
/// сохраняет старый рядом с суффиксом `.bak` и заменяет.
fn merge_maps_into(from: &Path, to: &Path) -> io::Result<()> {
    let Ok(entries) = fs::read_dir(from) else { return Ok(()) };
    for entry in entries.flatten() {
        let src = entry.path();
        if !src.is_file() {
            continue;
        }
        let dst = to.join(entry.file_name());
        if !dst.exists() {
            fs::copy(&src, &dst)?;
        } else {
            let src_len = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
            let dst_len = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
            if src_len > dst_len {
                let backup = dst.with_file_name(format!("{}.bak", entry.file_name().to_string_lossy()));
                if !backup.exists() {
                    let _ = fs::copy(&dst, &backup);
                }
                fs::copy(&src, &dst)?;
            }
        }
    }
    Ok(())
}

/// Делает папку `Maps` общей с обычной папкой игры (`VintagestoryData/Maps`): каждый мир хранится в своём
/// `<savegameId>.db`, поэтому серверы не мешают друг другу, а открытая карта сохраняется и при запуске напрямую.
fn share_maps(profile: &Path, game_data: &Path) -> io::Result<()> {
    let target = game_data.join("Maps");
    let link = profile.join("Maps");
    fs::create_dir_all(&target)?;

    if is_dir_link(&link) {
        return Ok(());
    }

    if link.exists() {
        merge_maps_into(&link, &target)?;
        let staging = profile.join("Maps.migrating");
        if staging.exists() {
            let _ = fs::remove_dir_all(&staging);
        }
        fs::rename(&link, &staging)?;
        if link_dir(&link, &target).is_ok() {
            let _ = fs::remove_dir_all(&staging);
        } else {
            let _ = fs::rename(&staging, &link);
        }
    } else if link_dir(&link, &target).is_err() {
        fs::create_dir_all(&link)?;
        merge_maps_into(&target, &link)?;
    }
    Ok(())
}

/// Готовит папку данных сервера. Настройки копируются один раз при создании, вход обновляется при каждом запуске.
///
/// `modPaths` заменяем всегда: в обычных настройках там абсолютный путь к старой папке модов,
/// и профиль загрузил бы чужие моды. Относительный `Mods` игра ищет в своей папке, там только её ядро.
///
/// Вход ищем только в файлах с тем же именем: ключ официальной версии нельзя отдавать сборке, которая проверяет его на чужом сервере.
pub fn prepare(profile: &Path, file: &str, game_data: Option<&Path>, other_profiles: &[PathBuf], user_mods: &[PathBuf]) -> io::Result<()> {
    fs::create_dir_all(profile.join("Mods"))?;

    if let Some(dir) = game_data {
        let _ = share_maps(profile, dir);
    }

    let settings_path = profile.join(file);
    let mut settings = if settings_path.exists() {
        read_settings(profile, file).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, format!("Файл настроек {file} повреждён или недоступен"))
        })?
    } else {
        let mut seed = game_data.and_then(|dir| read_settings(dir, file)).unwrap_or_else(|| json!({}));
        section(&mut seed, "stringListSettings").insert("disabledMods".into(), json!([]));
        seed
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
    if let Some((source, login)) = newest_login(&sources, file) {
        if source != profile {
            copy_login(&login, &mut settings);
        }
    }

    let bytes = serde_json::to_vec_pretty(&settings).map_err(io::Error::other)?;
    paths::write_private(&profile.join(file), &bytes)
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => dir_size(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Удаляет кеш игры с распакованными модами, недокачанные моды и миниатюры скриншотов: всё это создаётся заново.
/// Возвращает, сколько байт освобождено.
pub fn clear_cache(profiles: &Path, thumbnails: &Path) -> io::Result<u64> {
    let mut targets = vec![thumbnails.to_path_buf()];
    if let Ok(entries) = fs::read_dir(profiles) {
        for entry in entries.flatten() {
            targets.push(entry.path().join("Cache"));
            targets.push(entry.path().join(".mods-download"));
        }
    }
    let mut freed = 0;
    for target in targets {
        if fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir()) {
            let size = dir_size(&target);
            fs::remove_dir_all(&target)?;
            freed += size;
        }
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn clear_cache_keeps_everything_but_cache() {
        let root = std::env::temp_dir().join(format!("alegacy-clear-cache-{}", std::process::id()));
        let profile = root.join("profiles/main");
        fs::create_dir_all(profile.join("Cache/nested")).unwrap();
        fs::create_dir_all(profile.join("Mods")).unwrap();
        fs::write(profile.join("Cache/nested/a"), b"12345").unwrap();
        fs::write(profile.join("Mods/mod.zip"), b"1").unwrap();
        fs::create_dir_all(profile.join(".mods-download")).unwrap();
        fs::write(profile.join(".mods-download/part"), b"12").unwrap();
        fs::create_dir_all(root.join("thumbs")).unwrap();
        fs::write(root.join("thumbs/t"), b"123").unwrap();

        assert_eq!(clear_cache(&root.join("profiles"), &root.join("thumbs")).unwrap(), 10);
        assert!(!profile.join("Cache").exists());
        assert!(!profile.join(".mods-download").exists());
        assert!(!root.join("thumbs").exists());
        assert!(profile.join("Mods/mod.zip").exists());
        assert_eq!(clear_cache(&root.join("profiles"), &root.join("thumbs")).unwrap(), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;

    fn write(dir: &Path, value: Value) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(OFFICIAL_SETTINGS), serde_json::to_vec(&value).unwrap()).unwrap();
    }

    fn touch(dir: &Path, seconds: u64) {
        let file = fs::File::options().write(true).open(dir.join(OFFICIAL_SETTINGS)).unwrap();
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

        prepare(&profile, OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();

        let result = read_settings(&profile, OFFICIAL_SETTINGS).unwrap();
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
        let before = fs::read(game.join(OFFICIAL_SETTINGS)).unwrap();

        prepare(&root.path().join("test"), OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();

        assert_eq!(fs::read(game.join(OFFICIAL_SETTINGS)).unwrap(), before);
    }

    #[test]
    fn missing_game_data_gives_empty_profile_without_login() {
        let root = tempdir().unwrap();
        let profile = root.path().join("test");

        prepare(&profile, OFFICIAL_SETTINGS, None, &[], &[]).unwrap();

        assert!(!has_login(&read_settings(&profile, OFFICIAL_SETTINGS).unwrap()));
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

        prepare(&profile, OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();

        let result = read_settings(&profile, OFFICIAL_SETTINGS).unwrap();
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

        prepare(&profile, OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();

        assert_eq!(read_settings(&profile, OFFICIAL_SETTINGS).unwrap()["stringSettings"]["sessionkey"], "fresh");
    }

    #[test]
    fn login_from_another_profile_is_shared() {
        let root = tempdir().unwrap();
        let main = root.path().join("main");
        let test = root.path().join("test");
        write(&main, logged_in("from-main"));

        prepare(&test, OFFICIAL_SETTINGS, None, std::slice::from_ref(&main), &[]).unwrap();

        assert_eq!(read_settings(&test, OFFICIAL_SETTINGS).unwrap()["stringSettings"]["sessionkey"], "from-main");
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

        prepare(&profile, OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();

        assert_eq!(read_settings(&profile, OFFICIAL_SETTINGS).unwrap()["stringSettings"]["sessionkey"], "kept");
    }

    #[test]
    fn broken_game_settings_do_not_fail() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(OFFICIAL_SETTINGS), b"{ broken").unwrap();

        prepare(&root.path().join("test"), OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn profile_settings_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempdir().unwrap();
        let profile = root.path().join("test");

        prepare(&profile, OFFICIAL_SETTINGS, None, &[], &[]).unwrap();

        let mode = fs::metadata(profile.join(OFFICIAL_SETTINGS)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn player_mod_folders_are_added_after_server_build() {
        let root = tempdir().unwrap();
        let profile = root.path().join("test");
        let extra = [root.path().join("user/all"), root.path().join("user/test")];

        prepare(&profile, OFFICIAL_SETTINGS, None, &[], &extra).unwrap();

        let saved: Value = serde_json::from_slice(&fs::read(profile.join("clientsettings.json")).unwrap()).unwrap();
        let paths = saved["stringListSettings"]["modPaths"].as_array().unwrap();
        assert_eq!(paths.len(), 4);
        assert_eq!(paths[3], json!(extra[1].to_string_lossy()));
        assert!(extra[0].is_dir());
    }

    #[test]
    fn trial_build_is_told_apart_by_its_library() {
        let root = tempdir().unwrap();
        assert_eq!(settings_file(root.path()), OFFICIAL_SETTINGS);
        let text = |value: &str| -> Vec<u8> { value.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        fs::write(root.path().join("VintagestoryLib.dll"), text("clientsettings.json")).unwrap();
        assert_eq!(settings_file(root.path()), OFFICIAL_SETTINGS);
        fs::write(root.path().join("VintagestoryLib.dll"), [b"x".to_vec(), text(FPLAY_SETTINGS)].concat()).unwrap();
        assert_eq!(settings_file(root.path()), FPLAY_SETTINGS);
    }

    #[test]
    fn trial_login_comes_from_its_own_file_and_reaches_other_profiles() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let (main, test) = (root.path().join("main"), root.path().join("test"));
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(FPLAY_SETTINGS), logged_in("trial").to_string()).unwrap();

        prepare(&main, FPLAY_SETTINGS, Some(&game), &[], &[]).unwrap();
        assert_eq!(read_settings(&main, FPLAY_SETTINGS).unwrap()["stringSettings"]["sessionkey"], "trial");
        assert!(!main.join(OFFICIAL_SETTINGS).exists());

        prepare(&test, FPLAY_SETTINGS, None, std::slice::from_ref(&main), &[]).unwrap();
        assert_eq!(read_settings(&test, FPLAY_SETTINGS).unwrap()["stringSettings"]["sessionkey"], "trial");
    }

    #[test]
    fn official_login_never_reaches_the_trial_file() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("main");
        write(&game, logged_in("official"));
        write(&profile, logged_in("official"));

        prepare(&profile, FPLAY_SETTINGS, Some(&game), &[], &[]).unwrap();

        let saved = fs::read_to_string(profile.join(FPLAY_SETTINGS)).unwrap();
        assert!(!saved.contains("official"));
        assert!(saved.contains("Mods"));
    }

    #[test]
    fn broken_profile_settings_are_not_overwritten() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("main");
        write(&game, logged_in("key"));
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join(OFFICIAL_SETTINGS), b"{ broken").unwrap();

        assert!(prepare(&profile, OFFICIAL_SETTINGS, Some(&game), &[], &[]).is_err());
        assert_eq!(fs::read(profile.join(OFFICIAL_SETTINGS)).unwrap(), b"{ broken");
    }

    #[test]
    fn bom_in_settings_is_accepted() {
        let root = tempdir().unwrap();
        let profile = root.path().join("main");
        fs::create_dir_all(&profile).unwrap();
        let mut bytes = b"\xEF\xBB\xBF".to_vec();
        bytes.extend_from_slice(&serde_json::to_vec(&logged_in("bom-key")).unwrap());
        fs::write(profile.join(OFFICIAL_SETTINGS), bytes).unwrap();

        prepare(&profile, OFFICIAL_SETTINGS, None, &[], &[]).unwrap();
        assert_eq!(read_settings(&profile, OFFICIAL_SETTINGS).unwrap()["stringSettings"]["sessionkey"], "bom-key");
    }

    #[test]
    fn new_profile_shares_maps_with_game_data() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("main");
        fs::create_dir_all(game.join("Maps")).unwrap();
        fs::write(game.join("Maps/world.db"), b"explored-data").unwrap();

        prepare(&profile, OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();

        assert!(is_dir_link(&profile.join("Maps")));
        assert_eq!(fs::read(profile.join("Maps/world.db")).unwrap(), b"explored-data");
        // Запись через профиль попадает в общую папку Maps.
        fs::write(profile.join("Maps/new.db"), b"from-launcher").unwrap();
        assert_eq!(fs::read(game.join("Maps/new.db")).unwrap(), b"from-launcher");
    }

    #[test]
    fn existing_profile_maps_are_merged_and_linked() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let profile = root.path().join("main");
        fs::create_dir_all(game.join("Maps")).unwrap();
        fs::create_dir_all(profile.join("Maps")).unwrap();
        fs::write(game.join("Maps/shared.db"), b"small").unwrap();
        fs::write(game.join("Maps/vanilla.db"), b"vanilla-only").unwrap();
        fs::write(profile.join("Maps/shared.db"), b"much-larger-launcher-map").unwrap();
        fs::write(profile.join("Maps/launcher.db"), b"launcher-only").unwrap();

        prepare(&profile, OFFICIAL_SETTINGS, Some(&game), &[], &[]).unwrap();

        assert!(is_dir_link(&profile.join("Maps")));
        assert_eq!(fs::read(game.join("Maps/shared.db")).unwrap(), b"much-larger-launcher-map");
        assert_eq!(fs::read(game.join("Maps/shared.db.bak")).unwrap(), b"small");
        assert_eq!(fs::read(game.join("Maps/vanilla.db")).unwrap(), b"vanilla-only");
        assert_eq!(fs::read(game.join("Maps/launcher.db")).unwrap(), b"launcher-only");
    }
}
