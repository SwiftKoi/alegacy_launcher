//! Скриншоты игры. Папка `Изображения/Vintagestory` не зависит от `--dataPath`, поэтому она общая для всех серверов.

use serde::Serialize;
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Debug, Serialize)]
pub struct Screenshot {
    pub name: String,
    pub path: PathBuf,
    pub modified: u64,
    pub size: u64,
    /// Готовая миниатюра, если она уже есть в кэше.
    pub thumb: Option<PathBuf>,
}

const THUMB_WIDTH: u32 = 480;
const THUMB_HEIGHT: u32 = 300;
const THUMB_QUALITY: u8 = 82;

pub fn folder() -> Option<PathBuf> {
    Some(dirs::picture_dir()?.join("Vintagestory"))
}

fn is_image(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp"].iter().any(|ext| name.ends_with(ext))
}

/// Новые сверху. Папки ещё нет, пока игрок не сделал первый скриншот.
pub fn list(folder: &Path) -> io::Result<Vec<Screenshot>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut shots = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || !is_image(&name) {
            continue;
        }
        let modified = meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        shots.push(Screenshot { name, path: entry.path(), modified: modified.map_or(0, |time| time.as_secs()), size: meta.len(), thumb: None });
    }
    shots.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.name.cmp(&a.name)));
    Ok(shots)
}

/// Имя приходит со страницы, поэтому только файл изображения прямо в этой папке.
pub fn resolve(folder: &Path, name: &str) -> Option<PathBuf> {
    let simple = !name.contains(['/', '\\', ':']) && !name.contains("..");
    (simple && is_image(name)).then(|| folder.join(name))
}

/// В имени дата и размер файла: если скриншот заменят, старая миниатюра не подойдёт.
pub fn thumb_path(cache: &Path, shot: &Screenshot) -> PathBuf {
    let name = crc32fast::hash(shot.name.as_bytes());
    cache.join(format!("{name:08x}-{}-{}.jpg", shot.modified, shot.size))
}

pub fn make_thumb(source: &Path, target: &Path) -> Result<(), String> {
    let picture = image::open(source).map_err(|error| error.to_string())?;
    let small = picture.thumbnail(THUMB_WIDTH, THUMB_HEIGHT).into_rgb8();
    let parent = target.parent().ok_or("Нет папки для миниатюры")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temp = target.with_extension("part");
    let file = fs::File::create(&temp).map_err(|error| error.to_string())?;
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(io::BufWriter::new(file), THUMB_QUALITY);
    if let Err(error) = small.write_with_encoder(encoder) {
        let _ = fs::remove_file(&temp);
        return Err(error.to_string());
    }
    fs::rename(&temp, target).map_err(|error| error.to_string())
}

/// Отмечает готовые миниатюры и убирает те, чьих скриншотов больше нет.
pub fn attach_thumbs(cache: &Path, shots: &mut [Screenshot]) {
    let mut keep = HashSet::new();
    for shot in shots.iter_mut() {
        let path = thumb_path(cache, shot);
        if path.is_file() {
            shot.thumb = Some(path.clone());
        }
        keep.insert(path);
    }
    let Ok(entries) = fs::read_dir(cache) else { return };
    for entry in entries.flatten() {
        if !keep.contains(&entry.path()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn missing_folder_is_an_empty_list() {
        let dir = tempdir().unwrap();
        assert!(list(&dir.path().join("none")).unwrap().is_empty());
    }

    #[test]
    fn lists_only_images_newest_name_first() {
        let dir = tempdir().unwrap();
        for name in ["2026-01-01.png", "2026-02-02.PNG", "notes.txt"] {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        fs::create_dir(dir.path().join("sub.png")).unwrap();
        let shots = list(dir.path()).unwrap();
        assert_eq!(shots.len(), 2);
        assert!(shots.iter().all(|shot| shot.name.to_lowercase().ends_with(".png")));
    }

    fn picture(path: &Path, width: u32, height: u32) {
        image::RgbaImage::new(width, height).save(path).unwrap();
    }

    #[test]
    fn thumbnail_is_small_jpeg_and_keeps_proportions() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("shot.png");
        picture(&source, 2560, 1280);
        let target = dir.path().join("cache/thumb.jpg");

        make_thumb(&source, &target).unwrap();

        let small = image::open(&target).unwrap();
        assert_eq!((small.width(), small.height()), (480, 240));
        assert!(!target.with_extension("part").exists());
    }

    #[test]
    fn broken_picture_leaves_no_thumbnail() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("shot.png");
        fs::write(&source, b"not a picture").unwrap();
        let target = dir.path().join("thumb.jpg");
        assert!(make_thumb(&source, &target).is_err());
        assert!(!target.exists());
    }

    #[test]
    fn thumbs_are_attached_and_stale_ones_removed() {
        let dir = tempdir().unwrap();
        let shots_dir = dir.path().join("shots");
        let cache = dir.path().join("cache");
        fs::create_dir_all(&shots_dir).unwrap();
        fs::create_dir_all(&cache).unwrap();
        picture(&shots_dir.join("a.png"), 16, 16);
        picture(&shots_dir.join("b.png"), 16, 16);
        fs::write(cache.join("deleted-shot.jpg"), b"x").unwrap();

        let mut shots = list(&shots_dir).unwrap();
        let ready = shots.iter().find(|shot| shot.name == "a.png").unwrap();
        fs::write(thumb_path(&cache, ready), b"x").unwrap();
        attach_thumbs(&cache, &mut shots);

        assert!(shots.iter().find(|shot| shot.name == "a.png").unwrap().thumb.is_some());
        assert!(shots.iter().find(|shot| shot.name == "b.png").unwrap().thumb.is_none());
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
    }

    #[test]
    fn replaced_screenshot_gets_new_thumbnail_path() {
        let cache = Path::new("/cache");
        let mut shot = Screenshot { name: "a.png".into(), path: "/a.png".into(), modified: 1, size: 2, thumb: None };
        let first = thumb_path(cache, &shot);
        shot.size = 3;
        assert_ne!(first, thumb_path(cache, &shot));
    }

    #[test]
    fn resolve_stays_inside_folder() {
        let dir = Path::new("/shots");
        assert_eq!(resolve(dir, "a.png"), Some(dir.join("a.png")));
        for bad in ["../a.png", "sub/a.png", "sub\\a.png", "C:a.png", "a.txt"] {
            assert_eq!(resolve(dir, bad), None, "{bad}");
        }
    }
}
