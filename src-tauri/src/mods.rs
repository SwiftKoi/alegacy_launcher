//! Моды сервера из архива на сайте. Файлы лежат в нём без сжатия, поэтому оглавление даёт размер и CRC-32
//! каждого мода, а скачать можно только изменившиеся. Сравниваем содержимое: сборка с той же версией
//! часто отличается только им.

use crc32fast::Hasher;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

const EOCD_SIGNATURE: &[u8] = b"PK\x05\x06";
const CENTRAL_SIGNATURE: &[u8] = b"PK\x01\x02";
const LOCAL_SIGNATURE: &[u8] = b"PK\x03\x04";
const EOCD_SIZE: usize = 22;
const CENTRAL_SIZE: usize = 46;
const LOCAL_SIZE: u64 = 30;
const MAX_TAIL: u64 = EOCD_SIZE as u64 + u16::MAX as u64;
const ATTEMPTS: u32 = 2;
/// Запрос стоит примерно столько, сколько идёт мегабайт, поэтому короткий пропуск дешевле нового запроса.
const MAX_SKIP: u64 = 1024 * 1024;

pub trait Source {
    /// Последние `len` байт архива и его полный размер.
    fn tail(&self, len: u64) -> Result<(Vec<u8>, u64), String>;
    fn open(&self, start: u64, len: u64) -> Result<Box<dyn Read>, String>;
}

pub struct HttpArchive {
    pub url: String,
    /// Пароль игрового сервера, если его моды закрыты от посторонних.
    pub password: Option<String>,
}

/// Такой текст ошибки значит, что сервер не принял пароль и спрашивать надо игрока.
pub const PASSWORD_REJECTED: &str = "Сервер не принял пароль";

/// В заголовке допустимы только простые символы, а пароль может быть любым.
fn encode_header(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

impl HttpArchive {
    fn request(&self, range: &str) -> Result<ureq::Response, String> {
        // Общего предела нет: на медленном интернете мод может качаться долго, важно лишь, чтобы данные шли.
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(30))
            .build();
        let mut request = agent.get(&self.url).set("Range", range);
        if let Some(password) = &self.password {
            request = request.set("X-Server-Password", &encode_header(password));
        }
        let response = request.call().map_err(|error| match error {
            ureq::Error::Status(401, _) => PASSWORD_REJECTED.to_string(),
            ureq::Error::Status(429, _) => "Слишком много неверных паролей. Подождите 10 минут".to_string(),
            other => other.to_string(),
        })?;
        // Иначе сервер пришлёт весь архив с начала, и это окажется не тот файл.
        if response.status() != 206 {
            return Err("Сайт не поддержал частичную загрузку".into());
        }
        Ok(response)
    }
}

impl Source for HttpArchive {
    fn tail(&self, len: u64) -> Result<(Vec<u8>, u64), String> {
        let response = self.request(&format!("bytes=-{len}"))?;
        let total = response
            .header("Content-Range")
            .and_then(|value| value.rsplit('/').next())
            .and_then(|value| value.parse().ok())
            .ok_or("Сайт не сообщил размер архива")?;
        let mut bytes = Vec::new();
        response.into_reader().take(len).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        Ok((bytes, total))
    }

    fn open(&self, start: u64, len: u64) -> Result<Box<dyn Read>, String> {
        let response = self.request(&format!("bytes={start}-{}", start + len - 1))?;
        Ok(Box::new(response.into_reader().take(len)))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub crc: u32,
    pub offset: u64,
    /// Где начинается следующая запись: длина заголовка видна только в нём самом.
    pub end: u64,
}

#[derive(Clone, Serialize)]
pub struct Progress {
    pub phase: &'static str,
    pub file: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub updated: usize,
    pub removed: usize,
    /// Сайт не ответил, моды сверены с запасной копией.
    pub fallback: bool,
}

#[derive(Default, Deserialize, Serialize)]
struct State {
    managed: BTreeSet<String>,
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Имя приходит из сети и становится путём на диске, поэтому только простое имя файла.
pub fn is_safe_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
        && !name.starts_with('.')
        && !name.contains("..")
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':') || c.is_control())
}

pub fn read_directory(source: &dyn Source) -> Result<Vec<Entry>, String> {
    let broken = || "Архив модов повреждён".to_string();
    let (tail, total) = source.tail(MAX_TAIL)?;
    let tail_start = total.checked_sub(tail.len() as u64).ok_or_else(broken)?;
    let eocd = tail.windows(4).rposition(|window| window == EOCD_SIGNATURE).ok_or_else(broken)?;
    let count = read_u16(&tail, eocd + 10).ok_or_else(broken)?;
    let size = read_u32(&tail, eocd + 12).ok_or_else(broken)?;
    let offset = read_u32(&tail, eocd + 16).ok_or_else(broken)?;
    if count == u16::MAX || size == u32::MAX || offset == u32::MAX {
        return Err("Архив модов слишком большой для этой версии лаунчера".into());
    }

    let central = if u64::from(offset) >= tail_start {
        let start = (u64::from(offset) - tail_start) as usize;
        tail.get(start..start + size as usize).ok_or_else(broken)?.to_vec()
    } else {
        let mut bytes = Vec::new();
        source.open(offset.into(), size.into())?.read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        bytes
    };
    let mut entries = Vec::with_capacity(count.into());
    let mut at = 0;
    while at < central.len() {
        if central.get(at..at + 4) != Some(CENTRAL_SIGNATURE) || at + CENTRAL_SIZE > central.len() {
            return Err(broken());
        }
        let field16 = |shift| read_u16(&central, at + shift).ok_or_else(broken);
        let field32 = |shift| read_u32(&central, at + shift).ok_or_else(broken);
        let name_len = usize::from(field16(28)?);
        let name = central.get(at + CENTRAL_SIZE..at + CENTRAL_SIZE + name_len).ok_or_else(broken)?;
        let name = String::from_utf8(name.to_vec()).map_err(|_| broken())?;
        if !is_safe_name(&name) {
            return Err(format!("В архиве модов недопустимое имя файла: {name}"));
        }
        if field16(10)? != 0 || field32(20)? != field32(24)? {
            return Err(format!("Мод {name} в архиве сжат, скачать его отдельно нельзя"));
        }
        entries.push(Entry { name, size: field32(24)?.into(), crc: field32(16)?, offset: field32(42)?.into(), end: 0 });
        at += CENTRAL_SIZE + name_len + usize::from(field16(30)?) + usize::from(field16(32)?);
    }
    if entries.len() != usize::from(count) {
        return Err(broken());
    }
    entries.sort_by_key(|entry| entry.offset);
    let starts: Vec<u64> = entries.iter().skip(1).map(|entry| entry.offset).chain([offset.into()]).collect();
    for (entry, end) in entries.iter_mut().zip(starts) {
        entry.end = end;
    }
    Ok(entries)
}

fn file_crc(path: &Path) -> io::Result<u32> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Hasher::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hasher.finalize());
        }
        hasher.update(&buffer[..read]);
    }
}

fn is_current(entry: &Entry, path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.len() == entry.size) && file_crc(path).is_ok_and(|crc| crc == entry.crc)
}

/// Считает CRC и прогресс прямо во время записи, чтобы файл не пришлось читать второй раз.
struct Tracked<'a> {
    file: fs::File,
    hasher: Hasher,
    on_write: &'a mut dyn FnMut(u64),
}

impl Write for Tracked<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.file.write(bytes)?;
        self.hasher.update(&bytes[..written]);
        (self.on_write)(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn read_header(stream: &mut dyn Read, entry: &Entry) -> Result<u64, String> {
    let changed = || format!("Архив изменился во время загрузки: {}", entry.name);
    let mut header = [0; LOCAL_SIZE as usize];
    stream.read_exact(&mut header).map_err(|error| error.to_string())?;
    if &header[..4] != LOCAL_SIGNATURE {
        return Err(changed());
    }
    let name_len = read_u16(&header, 26).ok_or_else(changed)?;
    let extra_len = read_u16(&header, 28).ok_or_else(changed)?;
    let rest = u64::from(name_len) + u64::from(extra_len);
    if io::copy(&mut stream.take(rest), &mut io::sink()).map_err(|error| error.to_string())? != rest {
        return Err("Загрузка оборвалась".into());
    }
    Ok(LOCAL_SIZE + rest)
}

/// Возвращает, сколько байт потока занял мод вместе с заголовком.
fn receive(stream: &mut dyn Read, entry: &Entry, target: &Path, on_write: &mut dyn FnMut(u64)) -> Result<u64, String> {
    let header = read_header(stream, entry)?;
    let file = fs::File::create(target).map_err(|error| error.to_string())?;
    let mut tracked = Tracked { file, hasher: Hasher::new(), on_write };
    let copied = io::copy(&mut stream.take(entry.size), &mut tracked).map_err(|error| error.to_string())?;
    if copied != entry.size {
        return Err("Загрузка оборвалась".into());
    }
    tracked.file.sync_all().map_err(|error| error.to_string())?;
    if tracked.hasher.finalize() != entry.crc {
        return Err(format!("Файл скачался с ошибкой: {}", entry.name));
    }
    Ok(header + entry.size)
}

/// Сколько записей с начала списка можно скачать одним запросом.
fn run_length(stale: &[&Entry]) -> usize {
    1 + stale.windows(2).take_while(|pair| pair[1].offset - pair[0].end <= MAX_SKIP).count()
}

fn load_state(path: &Path) -> State {
    fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save_state(path: &Path, managed: BTreeSet<String>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&State { managed }).map_err(|error| error.to_string())?;
    fs::write(path, bytes).map_err(|error| error.to_string())
}

/// Запасной источник только добавляет файлы к списку тех, что поставил сам лаунчер.
pub fn remember_managed(profile: &Path, names: impl Iterator<Item = String>) -> Result<(), String> {
    let path = profile.join("mods-state.json");
    let mut managed = load_state(&path).managed;
    managed.extend(names);
    save_state(&path, managed)
}

/// Приводит `Mods` профиля к архиву. Файл заменяется только после проверки, а удаляются лишь моды,
/// которые поставил сам лаунчер: то, что игрок положил в папку, остаётся.
pub fn sync(source: &dyn Source, profile: &Path, progress: &mut dyn FnMut(Progress)) -> Result<Summary, String> {
    let io_error = |error: io::Error| error.to_string();
    let mods = profile.join("Mods");
    let temp = profile.join(".mods-download");
    let state_path = profile.join("mods-state.json");
    fs::create_dir_all(&mods).map_err(io_error)?;

    progress(Progress { phase: "check", file: String::new(), done: 0, total: 0 });
    let entries = read_directory(source)?;
    let previous = load_state(&state_path).managed;
    let wanted: BTreeSet<String> = entries.iter().map(|entry| entry.name.clone()).collect();
    let stale: Vec<&Entry> = entries.iter().filter(|entry| !is_current(entry, &mods.join(&entry.name))).collect();

    // Сначала запись: если загрузку прервут, эти файлы всё равно будут считаться нашими.
    save_state(&state_path, previous.union(&wanted).cloned().collect())?;
    let _ = fs::remove_dir_all(&temp);
    fs::create_dir_all(&temp).map_err(io_error)?;

    let total: u64 = stale.iter().map(|entry| entry.size).sum();
    let mut finished = 0;
    let mut next = 0;
    let mut failures = 0;
    while next < stale.len() {
        let run = &stale[next..next + run_length(&stale[next..])];
        let before = next;
        let result = (|| {
            let (first, last) = (run[0], run[run.len() - 1]);
            let mut stream = source.open(first.offset, last.end - first.offset)?;
            let mut position = first.offset;
            for entry in run {
                let gap = entry.offset - position;
                if io::copy(&mut (&mut stream).take(gap), &mut io::sink()).map_err(|error| error.to_string())? != gap {
                    return Err("Загрузка оборвалась".to_string());
                }
                let target = temp.join(&entry.name);
                let mut done = finished;
                let mut on_write = |bytes: u64| {
                    done += bytes;
                    progress(Progress { phase: "download", file: entry.name.clone(), done, total });
                };
                let consumed = receive(&mut stream, entry, &target, &mut on_write)?;
                fs::rename(&target, mods.join(&entry.name)).map_err(|error| error.to_string())?;
                finished += entry.size;
                next += 1;
                position = entry.offset + consumed;
            }
            Ok(())
        })();
        if let Err(error) = result {
            // Скачанное остаётся, новый запрос продолжит со сбойного мода.
            failures = if next > before { 1 } else { failures + 1 };
            if failures >= ATTEMPTS {
                return Err(error);
            }
        }
    }

    let mut removed = 0;
    for name in previous.difference(&wanted).filter(|name| is_safe_name(name)) {
        match fs::remove_file(mods.join(name)) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    save_state(&state_path, wanted)?;
    let _ = fs::remove_dir_all(&temp);
    Ok(Summary { updated: stale.len(), removed, fallback: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_is_safe_for_a_header() {
        assert_eq!(encode_header("aZ09-_.~"), "aZ09-_.~");
        assert_eq!(encode_header("a b:ё"), "a%20b%3A%D1%91");
    }
    use std::cell::Cell;
    use tempfile::tempdir;

    struct Memory {
        bytes: Vec<u8>,
        corrupt_downloads: Cell<u32>,
        requests: Cell<u32>,
    }

    impl Memory {
        fn new(bytes: Vec<u8>) -> Self {
            Self { bytes, corrupt_downloads: Cell::new(0), requests: Cell::new(0) }
        }
    }

    impl Source for Memory {
        fn tail(&self, len: u64) -> Result<(Vec<u8>, u64), String> {
            let total = self.bytes.len() as u64;
            Ok((self.bytes[total.saturating_sub(len) as usize..].to_vec(), total))
        }

        fn open(&self, start: u64, len: u64) -> Result<Box<dyn Read>, String> {
            let mut chunk = self.bytes[start as usize..(start + len) as usize].to_vec();
            if chunk.get(..4) == Some(LOCAL_SIGNATURE) && self.corrupt_downloads.get() > 0 {
                self.corrupt_downloads.set(self.corrupt_downloads.get() - 1);
                *chunk.last_mut().unwrap() ^= 0xFF;
            }
            self.requests.set(self.requests.get() + 1);
            Ok(Box::new(io::Cursor::new(chunk)))
        }
    }

    fn archive_with_method(files: &[(&str, &[u8])], method: u16) -> Vec<u8> {
        let mut body = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let offset = body.len() as u32;
            let crc = crc32fast::hash(data);
            let common = |out: &mut Vec<u8>| {
                out.extend_from_slice(&method.to_le_bytes());
                out.extend_from_slice(&[0; 4]);
                out.extend_from_slice(&crc.to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
            };
            body.extend_from_slice(LOCAL_SIGNATURE);
            body.extend_from_slice(&[20, 0, 0, 0]);
            common(&mut body);
            body.extend_from_slice(name.as_bytes());
            body.extend_from_slice(data);

            central.extend_from_slice(CENTRAL_SIGNATURE);
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            common(&mut central);
            central.extend_from_slice(&[0; 10]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let offset = body.len() as u32;
        body.extend_from_slice(&central);
        body.extend_from_slice(EOCD_SIGNATURE);
        body.extend_from_slice(&[0; 4]);
        body.extend_from_slice(&(files.len() as u16).to_le_bytes());
        body.extend_from_slice(&(files.len() as u16).to_le_bytes());
        body.extend_from_slice(&(central.len() as u32).to_le_bytes());
        body.extend_from_slice(&offset.to_le_bytes());
        body.extend_from_slice(&[0; 2]);
        body
    }

    fn archive(files: &[(&str, &[u8])]) -> Memory {
        Memory::new(archive_with_method(files, 0))
    }

    fn run(source: &dyn Source, profile: &Path) -> Result<Summary, String> {
        sync(source, profile, &mut |_| {})
    }

    #[test]
    fn reads_directory_of_stored_archive() {
        let entries = read_directory(&archive(&[("a.zip", b"first"), ("b.zip", b"second one")])).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].name, "b.zip");
        assert_eq!(entries[1].size, 10);
        assert_eq!(entries[1].crc, crc32fast::hash(b"second one"));
    }

    #[test]
    fn first_run_downloads_everything_and_second_run_nothing() {
        let dir = tempdir().unwrap();
        let source = archive(&[("a.zip", b"first"), ("b.zip", b"second")]);

        assert_eq!(run(&source, dir.path()).unwrap(), Summary { updated: 2, removed: 0, fallback: false });
        assert_eq!(fs::read(dir.path().join("Mods/b.zip")).unwrap(), b"second");
        assert_eq!(run(&source, dir.path()).unwrap(), Summary::default());
        assert!(!dir.path().join(".mods-download").exists());
    }

    #[test]
    fn neighbouring_mods_come_in_one_request_and_up_to_date_mods_are_skipped() {
        let dir = tempdir().unwrap();
        let big = vec![7; (MAX_SKIP * 2) as usize];
        let files: [(&str, &[u8]); 4] = [("a.zip", b"aaa"), ("b.zip", b"bbb"), ("big.zip", &big), ("c.zip", b"ccc")];
        let source = archive(&files);

        run(&source, dir.path()).unwrap();
        assert_eq!(source.requests.get(), 1);

        for name in ["a.zip", "b.zip", "c.zip"] {
            fs::remove_file(dir.path().join("Mods").join(name)).unwrap();
        }
        source.requests.set(0);
        assert_eq!(run(&source, dir.path()).unwrap().updated, 3);
        assert_eq!(source.requests.get(), 2, "большой мод между ними не качаем");
        assert_eq!(fs::read(dir.path().join("Mods/b.zip")).unwrap(), b"bbb");
        assert_eq!(fs::read(dir.path().join("Mods/c.zip")).unwrap(), b"ccc");
    }

    #[test]
    fn download_resumes_from_failed_mod() {
        let dir = tempdir().unwrap();
        let source = archive(&[("a.zip", b"aaa"), ("b.zip", b"bbb")]);
        source.corrupt_downloads.set(1);

        assert_eq!(run(&source, dir.path()).unwrap().updated, 2);
        assert_eq!(fs::read(dir.path().join("Mods/a.zip")).unwrap(), b"aaa");
        assert_eq!(fs::read(dir.path().join("Mods/b.zip")).unwrap(), b"bbb");
    }

    #[test]
    fn same_size_with_other_content_is_replaced() {
        let dir = tempdir().unwrap();
        run(&archive(&[("mod_1.0.zip", b"build-one")]), dir.path()).unwrap();

        let summary = run(&archive(&[("mod_1.0.zip", b"build-two")]), dir.path()).unwrap();

        assert_eq!(summary.updated, 1);
        assert_eq!(fs::read(dir.path().join("Mods/mod_1.0.zip")).unwrap(), b"build-two");
    }

    #[test]
    fn tampered_local_file_is_restored() {
        let dir = tempdir().unwrap();
        let source = archive(&[("a.zip", b"original")]);
        run(&source, dir.path()).unwrap();
        fs::write(dir.path().join("Mods/a.zip"), b"tampered").unwrap();

        assert_eq!(run(&source, dir.path()).unwrap().updated, 1);
        assert_eq!(fs::read(dir.path().join("Mods/a.zip")).unwrap(), b"original");
    }

    #[test]
    fn removes_only_mods_the_launcher_installed() {
        let dir = tempdir().unwrap();
        run(&archive(&[("old_1.0.zip", b"old"), ("keep.zip", b"keep")]), dir.path()).unwrap();
        fs::write(dir.path().join("Mods/player.zip"), b"mine").unwrap();

        let summary = run(&archive(&[("keep.zip", b"keep")]), dir.path()).unwrap();

        assert_eq!(summary, Summary { updated: 0, removed: 1, fallback: false });
        assert!(!dir.path().join("Mods/old_1.0.zip").exists());
        assert!(dir.path().join("Mods/player.zip").exists());
    }

    #[test]
    fn corrupted_download_keeps_previous_file() {
        let dir = tempdir().unwrap();
        run(&archive(&[("a.zip", b"working build")]), dir.path()).unwrap();

        let source = archive(&[("a.zip", b"newer  build!")]);
        source.corrupt_downloads.set(ATTEMPTS);

        assert!(run(&source, dir.path()).is_err());
        assert_eq!(fs::read(dir.path().join("Mods/a.zip")).unwrap(), b"working build");
    }

    #[test]
    fn single_corrupted_download_is_retried() {
        let dir = tempdir().unwrap();
        let source = archive(&[("a.zip", b"some mod content")]);
        source.corrupt_downloads.set(1);

        assert_eq!(run(&source, dir.path()).unwrap().updated, 1);
        assert_eq!(fs::read(dir.path().join("Mods/a.zip")).unwrap(), b"some mod content");
    }

    #[test]
    fn unsafe_names_are_rejected() {
        for name in ["../evil.zip", "dir/evil.zip", "dir\\evil.zip", "C:evil.zip", ".hidden.zip", "evil.dll"] {
            assert!(!is_safe_name(name), "{name}");
            assert!(read_directory(&archive(&[(name, b"x")])).is_err(), "{name}");
        }
        assert!(is_safe_name("ExpandedFoods_2.0.0-dev.17.zip"));
    }

    #[test]
    fn compressed_entries_are_rejected() {
        let source = Memory::new(archive_with_method(&[("a.zip", b"x")], 8));
        assert!(read_directory(&source).is_err());
    }

    #[test]
    fn not_an_archive_is_an_error() {
        assert!(read_directory(&Memory::new(vec![0; 100])).is_err());
    }

    #[test]
    #[ignore = "скачивает настоящий архив с сайта"]
    fn syncs_live_archive() {
        let dir = tempdir().unwrap();
        let source = HttpArchive { url: "https://alegacy.online/mods/download/AshenLegacy-mods.zip".into(), password: None };
        let first = run(&source, dir.path()).unwrap();
        println!("first: {first:?}");
        assert!(first.updated > 0);
        assert_eq!(run(&source, dir.path()).unwrap(), Summary::default());
    }
}
