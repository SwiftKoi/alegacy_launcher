//! Новости с сайта. Запрос идёт из Rust: API не отдаёт заголовки CORS, а страница лаунчера работает с другого адреса.

use serde::Serialize;
use serde_json::Value;
use std::{fs, path::Path, time::Duration};

pub const SITE: &str = "https://alegacy.online";
const TIMEOUT: Duration = Duration::from_secs(8);
const LATEST_COUNT: u32 = 10;

#[derive(Serialize)]
pub struct NewsView {
    articles: Value,
    offline: bool,
}

fn get_json(path: &str) -> Result<Value, String> {
    let body = ureq::get(&format!("{SITE}{path}"))
        .timeout(TIMEOUT)
        .set("User-Agent", concat!("AlegacyLauncher/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|error| error.to_string())?
        .into_string()
        .map_err(|error| error.to_string())?;
    let value: Value = serde_json::from_str(&body).map_err(|error| error.to_string())?;
    if value["ok"] != Value::Bool(true) {
        return Err("Сайт вернул ошибку".into());
    }
    Ok(value)
}

/// Свежий список заменяет кэш. Без сети показываем прошлый список, чтобы страница не была пустой.
fn with_cache(fetched: Option<Value>, cache: &Path) -> Option<NewsView> {
    if let Some(articles) = fetched {
        if let Ok(bytes) = serde_json::to_vec(&articles) {
            let _ = fs::write(cache, bytes);
        }
        return Some(NewsView { articles, offline: false });
    }
    let articles = serde_json::from_slice(&fs::read(cache).ok()?).ok()?;
    Some(NewsView { articles, offline: true })
}

pub fn latest(cache: &Path) -> Option<NewsView> {
    let fetched = get_json(&format!("/articles/api/list?lang=ru&n={LATEST_COUNT}"))
        .ok()
        .map(|mut list| list["articles"].take())
        .filter(Value::is_array);
    with_cache(fetched, cache)
}

pub fn article(id: u32) -> Result<Value, String> {
    get_json(&format!("/articles/api/view?id={id}&lang=ru"))
}

/// В браузер уходят только обычные веб-ссылки: текст статьи не должен запускать что-то ещё.
pub fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn fresh_list_updates_cache_and_is_used_offline() {
        let dir = tempdir().unwrap();
        let cache = dir.path().join("news.json");

        let fresh = with_cache(Some(json!([{ "id": 1 }])), &cache).unwrap();
        assert!(!fresh.offline);

        let offline = with_cache(None, &cache).unwrap();
        assert!(offline.offline);
        assert_eq!(offline.articles, json!([{ "id": 1 }]));
    }

    #[test]
    fn no_network_and_no_cache_gives_nothing() {
        let dir = tempdir().unwrap();
        assert!(with_cache(None, &dir.path().join("news.json")).is_none());
    }

    #[test]
    fn only_web_links_can_be_opened() {
        assert!(is_web_url("https://mods.vintagestory.at/x"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("javascript:alert(1)"));
    }
}
