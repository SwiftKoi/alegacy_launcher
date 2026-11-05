//! Необязательные моды, которые лаунчер везёт с собой. Ставятся как обычные свои моды игрока.

use serde::Serialize;
use std::{fs, path::Path};

use crate::usermods::{self, UserMod};

struct Bundled {
    id: &'static str,
    mod_id: &'static str,
    name: &'static str,
    description: &'static str,
    steps: &'static [&'static str],
    file: &'static str,
    bytes: &'static [u8],
}

const BUNDLED: &[Bundled] = &[Bundled {
    id: "hitchlog",
    mod_id: "alegacyhitchlog",
    name: "Alegacy Hitch Log",
    description: "Записывает, что тормозит игру: FPS по модам и отчёты о зависаниях. Работает только у вас, на сервер не влияет.",
    steps: &[
        "Установите мод и зайдите на сервер. Запись начнётся примерно через 10 секунд.",
        "Поиграйте там, где игра тормозит.",
        "Напишите в чат .fpslog report, чтобы сохранить итоги.",
        "Откройте папку логов и отправьте администрации файлы alegacy-fps.log и alegacy-fps-summary.txt.",
        "Когда мод больше не нужен, удалите его: запись немного нагружает игру.",
    ],
    file: "AlegacyHitchLog.zip",
    bytes: include_bytes!("../optional-mods/AlegacyHitchLog.zip"),
}];

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionalMod {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    steps: &'static [&'static str],
    installed: bool,
}

pub fn list(installed: &[UserMod]) -> Vec<OptionalMod> {
    BUNDLED
        .iter()
        .map(|item| OptionalMod {
            id: item.id,
            name: item.name,
            description: item.description,
            steps: item.steps,
            installed: installed
                .iter()
                .any(|user_mod| user_mod.info.as_ref().is_some_and(|info| info.mod_id.eq_ignore_ascii_case(item.mod_id))),
        })
        .collect()
}

pub fn install(root: &Path, scopes: &[String], id: &str) -> Result<(), String> {
    let item = BUNDLED.iter().find(|item| item.id == id).ok_or("Такого мода нет")?;
    let temp = root.join(".optional");
    fs::create_dir_all(&temp).map_err(|error| error.to_string())?;
    let source = temp.join(item.file);
    let result = fs::write(&source, item.bytes).map_err(|error| error.to_string()).and_then(|()| usermods::add(root, scopes, &source));
    let _ = fs::remove_dir_all(&temp);
    result.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_mods_install_and_show_as_installed() {
        let root = std::env::temp_dir().join(format!("alegacy-optional-{}", std::process::id()));
        let scopes = vec![usermods::ALL.to_string()];
        for item in BUNDLED {
            install(&root, &scopes, item.id).unwrap();
        }
        let mods = usermods::list(&root, &scopes, &[]);
        assert_eq!(mods.len(), BUNDLED.len());
        assert!(list(&mods).iter().all(|item| item.installed));
        assert!(!root.join(".optional").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unknown_mod_is_refused() {
        assert!(install(Path::new("/nonexistent"), &[], "nope").is_err());
    }
}
