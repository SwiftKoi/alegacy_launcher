//! Настройки клиента из `clientsettings.json` профиля. В форму попадает только этот список: диапазоны взяты
//! из экрана настроек самой игры, а вход в аккаунт и служебные значения лаунчер показывать не должен.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::{fs, path::Path};

use crate::paths;

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bool,
    Int,
    Float,
}

#[derive(Clone, Copy, Serialize)]
pub struct Setting {
    pub key: &'static str,
    pub kind: Kind,
    pub group: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Во сколько раз значение на экране больше хранимого: 0.25 в файле это 25 %.
    pub scale: f64,
    pub unit: &'static str,
    pub options: &'static [(i32, &'static str)],
}

const GRAPHICS: &str = "Графика";
const SOUND: &str = "Звук";
const CONTROLS: &str = "Управление";
const INTERFACE: &str = "Интерфейс";

const fn toggle(key: &'static str, group: &'static str, label: &'static str, hint: &'static str, default: bool) -> Setting {
    Setting {
        key,
        kind: Kind::Bool,
        group,
        label,
        hint,
        default: if default { 1.0 } else { 0.0 },
        min: 0.0,
        max: 1.0,
        step: 1.0,
        scale: 1.0,
        unit: "",
        options: &[],
    }
}

#[allow(clippy::too_many_arguments)]
const fn int(key: &'static str, group: &'static str, label: &'static str, hint: &'static str, default: i32, min: i32, max: i32, step: i32, unit: &'static str) -> Setting {
    Setting {
        key,
        kind: Kind::Int,
        group,
        label,
        hint,
        default: default as f64,
        min: min as f64,
        max: max as f64,
        step: step as f64,
        scale: 1.0,
        unit,
        options: &[],
    }
}

#[allow(clippy::too_many_arguments)]
const fn float(key: &'static str, group: &'static str, label: &'static str, hint: &'static str, default: f64, min: f64, max: f64, step: f64, scale: f64, unit: &'static str) -> Setting {
    Setting { key, kind: Kind::Float, group, label, hint, default, min, max, step, scale, unit, options: &[] }
}

const fn choice(key: &'static str, group: &'static str, label: &'static str, hint: &'static str, default: i32, options: &'static [(i32, &'static str)]) -> Setting {
    let mut setting = int(key, group, label, hint, default, 0, 0, 1, "");
    setting.options = options;
    setting
}

pub const CATALOG: &[Setting] = &[
    int("viewDistance", GRAPHICS, "Дальность прорисовки", "Сильнее всего влияет на частоту кадров.", 256, 32, 1536, 32, " блоков"),
    int("fieldOfView", GRAPHICS, "Угол обзора", "", 70, 20, 150, 1, "°"),
    int("maxFps", GRAPHICS, "Предел кадров в секунду", "241 значит без ограничения.", 241, 15, 241, 1, ""),
    choice("vsyncMode", GRAPHICS, "Вертикальная синхронизация", "", 1, &[(0, "Выключена"), (1, "Включена"), (2, "Включена, со сном")]),
    float("ssaa", GRAPHICS, "Разрешение отрисовки", "Меньше 100 % заметно ускоряет игру, но картинка мягче.", 1.0, 0.25, 1.0, 0.25, 100.0, " %"),
    float("lodBiasFar", GRAPHICS, "Детализация вдали", "", 0.67, 0.35, 1.0, 0.01, 100.0, " %"),
    int("ssaoQuality", GRAPHICS, "Мягкие тени в углах (SSAO)", "0 значит выключено.", 0, 0, 2, 1, ""),
    int("shadowMapQuality", GRAPHICS, "Качество теней", "0 значит выключено.", 0, 0, 4, 1, ""),
    int("particleLevel", GRAPHICS, "Количество частиц", "", 100, 0, 100, 2, " %"),
    int("maxDynamicLights", GRAPHICS, "Источники света", "", 10, 0, 100, 1, ""),
    float("gammaLevel", GRAPHICS, "Гамма", "", 2.2, 0.3, 3.0, 0.05, 1.0, ""),
    toggle("bloom", GRAPHICS, "Свечение", "", true),
    toggle("fxaa", GRAPHICS, "Сглаживание (FXAA)", "", true),
    toggle("wavingStuff", GRAPHICS, "Колыхание растений", "", true),
    toggle("smoothShadows", GRAPHICS, "Плавные тени", "", true),
    toggle("ambientParticles", GRAPHICS, "Частицы окружения", "", true),
    toggle("liquidFoamAndShinyEffect", GRAPHICS, "Пена и блики на воде", "", true),
    toggle("highQualityAnimations", GRAPHICS, "Анимации высокого качества", "", true),
    int("masterSoundLevel", SOUND, "Общая громкость", "", 100, 0, 100, 1, " %"),
    int("soundLevel", SOUND, "Звуки", "", 100, 0, 100, 1, " %"),
    int("entitySoundLevel", SOUND, "Существа", "", 100, 0, 100, 1, " %"),
    int("ambientSoundLevel", SOUND, "Окружение", "", 100, 0, 100, 1, " %"),
    int("weatherSoundLevel", SOUND, "Погода", "", 100, 0, 100, 1, " %"),
    int("musicLevel", SOUND, "Музыка", "", 20, 0, 100, 1, " %"),
    int("mouseSensivity", CONTROLS, "Чувствительность мыши", "", 50, 1, 200, 5, ""),
    toggle("invertMouseYAxis", CONTROLS, "Инвертировать мышь по вертикали", "", false),
    toggle("toggleSprint", CONTROLS, "Бег по нажатию, а не удержанием", "", false),
    toggle("separateCtrlKeyForMouse", CONTROLS, "Отдельная клавиша Ctrl для мыши", "", false),
    toggle("immersiveMouseMode", CONTROLS, "Погружающий режим мыши", "", false),
    toggle("viewBobbing", CONTROLS, "Покачивание камеры при ходьбе", "", true),
    float("cameraShakeStrength", CONTROLS, "Сила тряски камеры", "", 1.0, 0.0, 1.0, 0.01, 100.0, " %"),
    float("guiScale", INTERFACE, "Масштаб интерфейса", "", 1.0, 0.5, 3.0, 0.125, 100.0, " %"),
    toggle("showCoordinateHud", INTERFACE, "Показывать координаты", "", false),
    toggle("showBlockInfoHud", INTERFACE, "Сведения о блоке под прицелом", "", true),
    toggle("showBlockInteractionHelp", INTERFACE, "Подсказки о действиях с блоком", "", true),
    toggle("autoChat", INTERFACE, "Открывать чат автоматически", "", true),
];

const fn section_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Bool => "boolSettings",
        Kind::Int => "intSettings",
        Kind::Float => "floatSettings",
    }
}

fn read_settings(profile: &Path, file: &str) -> Result<Value, String> {
    let raw = fs::read(profile.join(file)).map_err(|error| error.to_string())?;
    let bytes = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw);
    let value: Value = serde_json::from_slice(bytes).map_err(|_| "Файл настроек игры повреждён".to_string())?;
    if !value.is_object() {
        return Err("Файл настроек игры повреждён".into());
    }
    Ok(value)
}

/// Значения только для известных настроек. Чего нет в файле, то показываем как значение игры по умолчанию.
pub fn read_values(profile: &Path, file: &str) -> Result<Map<String, Value>, String> {
    let settings = read_settings(profile, file)?;
    let mut values = Map::new();
    for setting in CATALOG {
        let stored = &settings[section_name(setting.kind)][setting.key];
        let value = match setting.kind {
            Kind::Bool => json!(stored.as_bool().unwrap_or(setting.default != 0.0)),
            Kind::Int | Kind::Float => json!(stored.as_f64().unwrap_or(setting.default)),
        };
        values.insert(setting.key.into(), value);
    }
    Ok(values)
}

/// Приводит значение со страницы к типу и диапазону настройки.
fn normalize(setting: &Setting, value: &Value) -> Result<Value, String> {
    let bad = || format!("Недопустимое значение настройки {}", setting.key);
    match setting.kind {
        Kind::Bool => value.as_bool().map(Value::from).ok_or_else(bad),
        Kind::Int if !setting.options.is_empty() => {
            let number = value.as_i64().ok_or_else(bad)?;
            setting.options.iter().any(|(id, _)| i64::from(*id) == number).then(|| json!(number)).ok_or_else(bad)
        }
        Kind::Int => {
            let number = value.as_f64().filter(|number| number.is_finite()).ok_or_else(bad)?;
            Ok(json!(number.clamp(setting.min, setting.max).round() as i64))
        }
        Kind::Float => {
            let number = value.as_f64().filter(|number| number.is_finite()).ok_or_else(bad)?;
            Ok(json!(number.clamp(setting.min, setting.max)))
        }
    }
}

pub fn set_value(profile: &Path, file: &str, key: &str, value: &Value) -> Result<(), String> {
    let setting = CATALOG.iter().find(|setting| setting.key == key).ok_or("Такой настройки нет")?;
    let value = normalize(setting, value)?;
    let mut settings = read_settings(profile, file)?;
    let section = settings
        .as_object_mut()
        .ok_or("Файл настроек игры повреждён")?
        .entry(section_name(setting.kind))
        .or_insert_with(|| json!({}));
    section.as_object_mut().ok_or("Файл настроек игры повреждён")?.insert(key.into(), value);
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|error| error.to_string())?;
    paths::write_private(&profile.join(file), &bytes).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn profile(settings: Value) -> tempfile::TempDir {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("clientsettings.json"), settings.to_string()).unwrap();
        dir
    }

    #[test]
    fn login_data_never_reaches_the_form() {
        let dir = profile(json!({ "stringSettings": { "sessionkey": "secret" } }));
        let values = read_values(dir.path(), "clientsettings.json").unwrap();
        assert!(!values.contains_key("sessionkey"));
        assert!(!serde_json::to_string(&values).unwrap().contains("secret"));
        assert!(CATALOG.iter().all(|setting| !setting.key.to_lowercase().contains("session")));
    }

    #[test]
    fn missing_values_use_game_defaults() {
        let dir = profile(json!({ "intSettings": { "viewDistance": 160 } }));
        let values = read_values(dir.path(), "clientsettings.json").unwrap();
        assert_eq!(values["viewDistance"], json!(160.0));
        assert_eq!(values["fieldOfView"], json!(70.0));
        assert_eq!(values["bloom"], json!(true));
    }

    #[test]
    fn set_keeps_everything_else_in_file() {
        let dir = profile(json!({
            "stringSettings": { "sessionkey": "secret" },
            "intSettings": { "viewDistance": 160, "alegacyContraptionsVolume": 40 },
            "keyMapping": { "a": 1 }
        }));
        set_value(dir.path(), "clientsettings.json", "viewDistance", &json!(320)).unwrap();

        let saved: Value = serde_json::from_slice(&fs::read(dir.path().join("clientsettings.json")).unwrap()).unwrap();
        assert_eq!(saved["intSettings"]["viewDistance"], json!(320));
        assert_eq!(saved["intSettings"]["alegacyContraptionsVolume"], json!(40));
        assert_eq!(saved["stringSettings"]["sessionkey"], json!("secret"));
        assert_eq!(saved["keyMapping"]["a"], json!(1));
    }

    #[test]
    fn values_are_typed_and_clamped() {
        let dir = profile(json!({}));
        set_value(dir.path(), "clientsettings.json", "viewDistance", &json!(99999)).unwrap();
        set_value(dir.path(), "clientsettings.json", "guiScale", &json!(1.25)).unwrap();
        set_value(dir.path(), "clientsettings.json", "bloom", &json!(false)).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(dir.path().join("clientsettings.json")).unwrap()).unwrap();
        assert_eq!(saved["intSettings"]["viewDistance"], json!(1536));
        assert_eq!(saved["floatSettings"]["guiScale"], json!(1.25));
        assert_eq!(saved["boolSettings"]["bloom"], json!(false));
    }

    #[test]
    fn unknown_keys_and_bad_values_are_refused() {
        let dir = profile(json!({}));
        assert!(set_value(dir.path(), "clientsettings.json", "sessionkey", &json!("x")).is_err());
        assert!(set_value(dir.path(), "clientsettings.json", "bloom", &json!("yes")).is_err());
        assert!(set_value(dir.path(), "clientsettings.json", "vsyncMode", &json!(7)).is_err());
        assert!(set_value(dir.path(), "clientsettings.json", "viewDistance", &json!("far")).is_err());
    }

    #[test]
    fn broken_file_is_not_overwritten() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("clientsettings.json");
        fs::write(&path, b"{ broken").unwrap();
        assert!(set_value(dir.path(), "clientsettings.json", "bloom", &json!(true)).is_err());
        assert_eq!(fs::read(path).unwrap(), b"{ broken");
    }
}
