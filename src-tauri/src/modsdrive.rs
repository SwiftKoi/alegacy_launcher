//! Запасной источник модов, когда архив на сайте недоступен: папка на Google Диске, по файлу на мод.
//! Контрольных сумм Диск без ключа не отдаёт, поэтому устаревшим считается файл, загруженный на Диск позже локального.
//! Удалять здесь ничего нельзя: нет уверенности, что список папки полон. Лишнее уберёт следующая сверка с сайтом.

use std::{
    fs,
    io::{self, Read},
    path::Path,
    time::{Duration, SystemTime},
};

use crate::mods::{self, Progress, Summary};

const LIST_URL: &str = "https://drive.google.com/embeddedfolderview?id=";
const FILE_URL: &str = "https://drive.usercontent.google.com/download";
const ATTEMPTS: u32 = 2;
/// Диск отвечает на запрос о файле несколько секунд, а модов около сотни.
const CHECK_THREADS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteFile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug)]
pub struct FileInfo {
    pub size: u64,
    pub modified: SystemTime,
}

pub trait Folder: Sync {
    fn list(&self) -> Result<Vec<RemoteFile>, String>;
    fn info(&self, id: &str) -> Result<FileInfo, String>;
    fn open(&self, id: &str) -> Result<Box<dyn Read>, String>;
}

pub struct DriveFolder {
    pub id: String,
}

fn request(url: &str) -> Result<ureq::Response, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(30))
        .build();
    agent
        .get(url)
        .set("User-Agent", concat!("AlegacyLauncher/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|error| error.to_string())
}

fn request_file(id: &str) -> Result<ureq::Response, String> {
    let response = request(&format!("{FILE_URL}?id={id}&export=download&confirm=t"))?;
    // Вместо файла Диск присылает страницу, например когда исчерпан лимит скачиваний.
    if response.content_type() == "text/html" {
        return Err("Google Диск не отдал файл".into());
    }
    Ok(response)
}

impl Folder for DriveFolder {
    fn list(&self) -> Result<Vec<RemoteFile>, String> {
        let html = request(&format!("{LIST_URL}{}", self.id))?.into_string().map_err(|error| error.to_string())?;
        Ok(parse_listing(&html))
    }

    fn info(&self, id: &str) -> Result<FileInfo, String> {
        let response = request_file(id)?;
        let size = response.header("Content-Length").and_then(|value| value.parse().ok());
        let modified = response.header("Last-Modified").and_then(|value| httpdate::parse_http_date(value).ok());
        match (size, modified) {
            (Some(size), Some(modified)) => Ok(FileInfo { size, modified }),
            _ => Err("Google Диск не сообщил размер и дату файла".into()),
        }
    }

    fn open(&self, id: &str) -> Result<Box<dyn Read>, String> {
        Ok(Box::new(request_file(id)?.into_reader()))
    }
}

fn is_file_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn unescape(text: &str) -> String {
    text.replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Страница папки без ключа API. Всё, что не похоже на мод, пропускаем: имя станет путём на диске.
fn parse_listing(html: &str) -> Vec<RemoteFile> {
    html.split("id=\"entry-")
        .skip(1)
        .filter_map(|part| {
            let id = part.split('"').next()?;
            let (_, title) = part.split_once("flip-entry-title\">")?;
            let name = unescape(title.split('<').next()?);
            (is_file_id(id) && mods::is_safe_name(&name)).then(|| RemoteFile { id: id.to_string(), name })
        })
        .collect()
}

fn retry<T>(mut action: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    let mut result = action();
    for _ in 1..ATTEMPTS {
        if result.is_ok() {
            break;
        }
        result = action();
    }
    result
}

fn read_infos(folder: &dyn Folder, files: &[RemoteFile]) -> Result<Vec<FileInfo>, String> {
    let chunk = files.len().div_ceil(CHECK_THREADS).max(1);
    std::thread::scope(|scope| {
        let workers: Vec<_> = files
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || part.iter().map(|file| retry(|| folder.info(&file.id))).collect::<Result<Vec<_>, _>>())
            })
            .collect();
        let mut infos = Vec::with_capacity(files.len());
        for worker in workers {
            infos.extend(worker.join().map_err(|_| "Проверка модов на Google Диске прервалась".to_string())??);
        }
        Ok(infos)
    })
}

fn is_outdated(path: &Path, info: &FileInfo) -> bool {
    fs::metadata(path).and_then(|meta| meta.modified()).map_or(true, |local| local < info.modified)
}

/// Заменяет мод только целым файлом: правильной длины и открывающимся как архив.
fn download(folder: &dyn Folder, file: &RemoteFile, size: u64, target: &Path, on_read: &mut dyn FnMut(u64)) -> Result<(), String> {
    let mut stream = folder.open(&file.id)?;
    let mut output = fs::File::create(target).map_err(|error| error.to_string())?;
    let mut received = 0;
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let read = stream.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        io::Write::write_all(&mut output, &buffer[..read]).map_err(|error| error.to_string())?;
        received += read as u64;
        on_read(read as u64);
    }
    output.sync_all().map_err(|error| error.to_string())?;
    drop(output);
    if received != size {
        return Err("Загрузка оборвалась".into());
    }
    let opened = fs::File::open(target).map_err(|error| error.to_string())?;
    zip::ZipArchive::new(opened).map_err(|_| format!("Файл скачался с ошибкой: {}", file.name))?;
    Ok(())
}

pub fn sync(folder: &dyn Folder, profile: &Path, progress: &mut dyn FnMut(Progress)) -> Result<Summary, String> {
    let io_error = |error: io::Error| error.to_string();
    let mods_dir = profile.join("Mods");
    let temp = profile.join(".mods-download");
    fs::create_dir_all(&mods_dir).map_err(io_error)?;

    progress(Progress { phase: "check", file: String::new(), done: 0, total: 0 });
    let files = retry(|| folder.list())?;
    if files.is_empty() {
        return Err("Папка модов на Google Диске пуста или недоступна".into());
    }
    let infos = read_infos(folder, &files)?;
    let stale: Vec<(&RemoteFile, &FileInfo)> =
        files.iter().zip(&infos).filter(|(file, info)| is_outdated(&mods_dir.join(&file.name), info)).collect();

    mods::remember_managed(profile, files.iter().map(|file| file.name.clone()))?;
    let _ = fs::remove_dir_all(&temp);
    fs::create_dir_all(&temp).map_err(io_error)?;

    let total = stale.iter().map(|(_, info)| info.size).sum();
    let mut finished = 0;
    for (file, info) in &stale {
        let target = temp.join(&file.name);
        let mut last_error = None;
        for _ in 0..ATTEMPTS {
            let mut done = finished;
            let mut on_read = |bytes: u64| {
                done += bytes;
                progress(Progress { phase: "download", file: file.name.clone(), done, total });
            };
            match download(folder, file, info.size, &target, &mut on_read) {
                Ok(()) => {
                    last_error = None;
                    break;
                }
                Err(error) => last_error = Some(error),
            }
        }
        if let Some(error) = last_error {
            return Err(error);
        }
        fs::rename(&target, mods_dir.join(&file.name)).map_err(io_error)?;
        finished += info.size;
    }
    let _ = fs::remove_dir_all(&temp);
    Ok(Summary { updated: stale.len(), removed: 0, fallback: true })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        io::{Cursor, Write},
        sync::Mutex,
    };
    use tempfile::tempdir;

    fn mod_zip(content: &[u8]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("modinfo.json", zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(content).unwrap();
        writer.finish().unwrap().into_inner()
    }

    #[derive(Default)]
    struct Memory {
        files: HashMap<String, (Vec<u8>, SystemTime)>,
        failures: Mutex<HashMap<String, u32>>,
    }

    impl Memory {
        fn with(mut self, name: &str, bytes: Vec<u8>, modified: SystemTime) -> Self {
            self.files.insert(name.to_string(), (bytes, modified));
            self
        }
    }

    impl Folder for Memory {
        fn list(&self) -> Result<Vec<RemoteFile>, String> {
            Ok(self.files.keys().map(|name| RemoteFile { id: name.clone(), name: name.clone() }).collect())
        }

        fn info(&self, id: &str) -> Result<FileInfo, String> {
            let (bytes, modified) = &self.files[id];
            Ok(FileInfo { size: bytes.len() as u64, modified: *modified })
        }

        fn open(&self, id: &str) -> Result<Box<dyn Read>, String> {
            let mut failures = self.failures.lock().unwrap();
            let left = failures.entry(id.to_string()).or_default();
            if *left > 0 {
                *left -= 1;
                return Err("сбой".into());
            }
            Ok(Box::new(Cursor::new(self.files[id].0.clone())))
        }
    }

    fn set_age(path: &Path, modified: SystemTime) {
        fs::File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
    }

    fn days_ago(days: u64) -> SystemTime {
        SystemTime::now() - Duration::from_secs(days * 86_400)
    }

    #[test]
    fn listing_gives_mods_and_skips_anything_else() {
        let html = r#"<div class="flip-entry" id="entry-1aB_c-9" tabindex="0"><div class="flip-entry-info"><div class="flip-entry-title">Goat &amp; Mod 1.3.zip</div></div></div>
            <div class="flip-entry" id="entry-2" tabindex="0"><div class="flip-entry-title">desktop.ini</div></div>
            <div class="flip-entry" id="entry-3" tabindex="0"><div class="flip-entry-title">..&#39;evil.zip</div></div>
            <div class="flip-entry" id="entry-4/x" tabindex="0"><div class="flip-entry-title">bad-id.zip</div></div>"#;
        assert_eq!(parse_listing(html), vec![RemoteFile { id: "1aB_c-9".into(), name: "Goat & Mod 1.3.zip".into() }]);
        assert!(parse_listing("<html>Войдите в аккаунт</html>").is_empty());
    }

    #[test]
    fn downloads_missing_and_newer_files_only() {
        let dir = tempdir().unwrap();
        let mods_dir = dir.path().join("Mods");
        fs::create_dir_all(&mods_dir).unwrap();
        for name in ["newer.zip", "older.zip", "own.zip"] {
            fs::write(mods_dir.join(name), b"local").unwrap();
            set_age(&mods_dir.join(name), days_ago(5));
        }
        let folder = Memory::default()
            .with("missing.zip", mod_zip(b"missing"), days_ago(9))
            .with("newer.zip", mod_zip(b"newer"), days_ago(1))
            .with("older.zip", mod_zip(b"older"), days_ago(9));

        let summary = sync(&folder, dir.path(), &mut |_| {}).unwrap();

        assert_eq!(summary, Summary { updated: 2, removed: 0, fallback: true });
        assert_eq!(fs::read(mods_dir.join("missing.zip")).unwrap(), folder.files["missing.zip"].0);
        assert_eq!(fs::read(mods_dir.join("newer.zip")).unwrap(), folder.files["newer.zip"].0);
        // Локальный файл свежее копии на Диске: откатывать его нельзя. Чужой файл тоже остаётся.
        assert_eq!(fs::read(mods_dir.join("older.zip")).unwrap(), b"local");
        assert_eq!(fs::read(mods_dir.join("own.zip")).unwrap(), b"local");
        assert!(!dir.path().join(".mods-download").exists());

        assert_eq!(sync(&folder, dir.path(), &mut |_| {}).unwrap().updated, 0);
    }

    #[test]
    fn broken_download_keeps_the_old_file() {
        let dir = tempdir().unwrap();
        let mods_dir = dir.path().join("Mods");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::write(mods_dir.join("a.zip"), b"local").unwrap();
        set_age(&mods_dir.join("a.zip"), days_ago(5));
        let folder = Memory::default().with("a.zip", b"not a zip".to_vec(), days_ago(1));

        assert!(sync(&folder, dir.path(), &mut |_| {}).is_err());
        assert_eq!(fs::read(mods_dir.join("a.zip")).unwrap(), b"local");
    }

    #[test]
    fn one_failed_request_is_retried_and_two_are_not_hidden() {
        let dir = tempdir().unwrap();
        let folder = Memory::default().with("a.zip", mod_zip(b"a"), days_ago(1));
        folder.failures.lock().unwrap().insert("a.zip".into(), 1);
        assert_eq!(sync(&folder, dir.path(), &mut |_| {}).unwrap().updated, 1);

        let dir = tempdir().unwrap();
        folder.failures.lock().unwrap().insert("a.zip".into(), 2);
        assert!(sync(&folder, dir.path(), &mut |_| {}).is_err());
    }

    #[test]
    fn empty_folder_is_an_error() {
        let dir = tempdir().unwrap();
        assert!(sync(&Memory::default(), dir.path(), &mut |_| {}).is_err());
    }

    #[test]
    #[ignore = "читает настоящую папку на Google Диске"]
    fn real_folder_lists_the_same_mods_as_the_site() {
        let folder = DriveFolder { id: "1wHL4i3jfuGCOgZPWNWkfgdAhchpNNVpj".into() };
        let files = folder.list().unwrap();
        let archive = mods::HttpArchive { url: "https://alegacy.online/mods/download/AshenLegacy-mods.zip".into(), password: None };
        let mut site: Vec<String> = mods::read_directory(&archive).unwrap().into_iter().map(|entry| entry.name).collect();
        let mut drive: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
        site.sort();
        drive.sort();
        assert_eq!(site, drive);
        assert!(folder.info(&files[0].id).unwrap().size > 0);
    }
}
