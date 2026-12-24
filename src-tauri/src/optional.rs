//! Необязательные моды, которые лаунчер везёт с собой. Ставятся как обычные свои моды игрока.

use semver::Version;
use serde::Serialize;
use std::{fs, path::Path};

use crate::usermods::{self, UserMod};

struct Bundled {
    id: &'static str,
    mod_id: &'static str,
    name: &'static str,
    version: &'static str,
    category: &'static str,
    description: &'static str,
    steps: &'static [&'static str],
    show_logs_button: bool,
    icon: &'static str,
    url: &'static str,
    file: &'static str,
    bytes: &'static [u8],
}

const BUNDLED: &[Bundled] = &[
    Bundled {
        id: "yantarelshaders",
        mod_id: "alegacyshaders",
        name: "Yantarel Shaders",
        version: "0.5.11",
        category: "Графика",
        description: "Кастомные шейдеры Alegacy: кинематографичное освещение, отражения в воде, дымка и глубина резкости. Пять пресетов и удобная настройка прямо в игре.",
        steps: &[
            "Установите мод и зайдите на сервер — пресет Cinematic включится автоматически.",
            "Откройте меню настроек сочетанием Ctrl + K или командой .shaders в чате.",
            "Переключайте пресеты стрелками, сравнивайте «До / После» и нажмите Save, чтобы сохранить.",
            "Дополнительный пакет Copper включается командой .shaderpack copper (вернуть обратно — .shaderpack off).",
            "Отключить шейдеры без удаления можно через General → Shaders → Off → Save.",
        ],
        show_logs_button: false,
        icon: "https://moddbcdn.vintagestory.at/00-logo-480_cb5220163b5d30482b17fffe35410956.png",
        url: "https://mods.vintagestory.at/yantarelshaders",
        file: "YantarelShaders.zip",
        bytes: include_bytes!("../optional-mods/YantarelShaders.zip"),
    },
    Bundled {
        id: "hitchlog",
        mod_id: "alegacyhitchlog",
        name: "Alegacy Hitch Log",
        version: "2.2.0",
        category: "Диагностика",
        description: "Помогает найти причину зависаний. Записывает FPS по модам, паузы сборщика мусора и время загрузки справочника. Работает только на вашем компьютере.",
        steps: &[
            "Установите мод и зайдите на сервер. Запись начнётся примерно через 10 секунд.",
            "Поиграйте там, где игра тормозит.",
            "Напишите в чат .fpslog report, чтобы сохранить итоги.",
            "Откройте папку логов и отправьте администрации файлы alegacy-fps.log и alegacy-fps-summary.txt.",
            "Когда мод больше не нужен, удалите его: запись немного нагружает игру.",
        ],
        show_logs_button: true,
        icon: "",
        url: "",
        file: "AlegacyHitchLog.zip",
        bytes: include_bytes!("../optional-mods/AlegacyHitchLog.zip"),
    },
];

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionalMod {
    id: &'static str,
    name: &'static str,
    version: &'static str,
    category: &'static str,
    description: &'static str,
    steps: &'static [&'static str],
    show_logs_button: bool,
    icon: &'static str,
    url: &'static str,
    installed: bool,
    update_available: bool,
}

impl Bundled {
    fn status(&self, installed: &[UserMod]) -> OptionalMod {
        let mut matches = installed.iter().filter_map(|m| m.info.as_ref())
            .filter(|info| info.mod_id.eq_ignore_ascii_case(self.mod_id));
        let current = matches.next();
        // Не заменяем вручную установленные новые, нестандартные или дублирующиеся сборки.
        let update_available = current.is_some_and(|info| {
            matches.next().is_none()
                && matches!((Version::parse(&info.version), Version::parse(self.version)),
                    (Ok(old), Ok(new)) if old.cmp_precedence(&new).is_lt())
        });
        OptionalMod {
            id: self.id,
            name: self.name,
            version: self.version,
            category: self.category,
            description: self.description,
            steps: self.steps,
            show_logs_button: self.show_logs_button,
            icon: self.icon,
            url: self.url,
            installed: current.is_some(),
            update_available,
        }
    }
}

pub fn list(installed: &[UserMod]) -> Vec<OptionalMod> {
    BUNDLED.iter().map(|item| item.status(installed)).collect()
}

pub fn install(root: &Path, scopes: &[String], id: &str) -> Result<(), String> {
    let item = BUNDLED.iter().find(|item| item.id == id).ok_or("Такого мода нет")?;
    let status = item.status(&usermods::list(root, scopes, &[]));
    if status.installed && !status.update_available {
        return Err("Этот мод уже установлен".into());
    }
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
    fn upgrade_keeps_server_scope_and_installs_the_advertised_version() {
        use std::io::Write;
        let hitchlog = BUNDLED.iter().find(|item| item.id == "hitchlog").unwrap();
        let root = tempfile::tempdir().unwrap();
        let scopes = vec![usermods::ALL.to_string(), "main".into()];
        let dir = root.path().join("main");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("AlegacyHitchLog.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        zip.start_file("modinfo.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"{"modid":"alegacyhitchlog","version":"2.0.0","side":"Client"}"#).unwrap();
        drop(zip.finish().unwrap());

        let status = || hitchlog.status(&usermods::list(root.path(), &scopes, &[]));
        assert!(status().update_available);
        install(root.path(), &scopes, "hitchlog").unwrap();
        let info = usermods::read_info(&path).unwrap();
        assert_eq!(info.mod_id, hitchlog.mod_id);
        assert_eq!(info.version, status().version);
        assert!(!status().update_available);
        assert!(install(root.path(), &scopes, "hitchlog").is_err());
        assert!(!root.path().join(usermods::ALL).exists());
    }

    #[test]
    fn never_offers_to_downgrade_or_replace_unknown_versions() {
        for item in BUNDLED {
            for version in ["9.10.0", "custom", ""] {
                let user_mod = UserMod {
                    file: item.file.into(), scope: usermods::ALL.into(), in_server_build: false,
                    info: Some(usermods::ModInfo {
                        mod_id: item.mod_id.into(), name: item.name.into(), version: version.into(),
                        side: "client".into(), required_on_server: false,
                    }),
                };
                assert!(!item.status(&[user_mod]).update_available);
            }
        }
    }

    #[test]
    fn unknown_mod_is_refused() {
        assert!(install(Path::new("/nonexistent"), &[], "nope").is_err());
    }
}
