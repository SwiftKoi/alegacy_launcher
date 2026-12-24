//! Новости с сайта. Запрос идёт из Rust: API не отдаёт заголовки CORS, а страница лаунчера работает с другого адреса.

use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Mutex, OnceLock},
    time::Duration,
};

pub const SITE: &str = "https://alegacy.online";
const TIMEOUT: Duration = Duration::from_secs(8);
const LATEST_COUNT: u32 = 10;
const USER_AGENT: &str = concat!("AlegacyLauncher/", env!("CARGO_PKG_VERSION"));

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::AgentBuilder::new().timeout(TIMEOUT).user_agent(USER_AGENT).build())
}

#[derive(Serialize)]
pub struct NewsView {
    articles: Value,
    offline: bool,
}

#[derive(Serialize)]
pub struct ModsCatalogView {
    html: String,
    offline: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteCacheView {
    pub news: Option<Value>,
    pub wiki_index: Option<Value>,
    pub rules_html: Option<String>,
    pub mods_html: Option<String>,
}

fn get_json(path: &str) -> Result<Value, String> {
    let body = agent()
        .get(&format!("{SITE}{path}"))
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

/// Читает сохранённый дисковый кэш сайта без обращения к сети, чтобы вкладки открывались мгновенно.
pub fn read_cached(dir: &Path) -> SiteCacheView {
    let read_json = |name: &str| fs::read(dir.join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let read_text = |name: &str| fs::read_to_string(dir.join(name)).ok().filter(|s| !s.is_empty());
    SiteCacheView {
        news: read_json("news-cache.json"),
        wiki_index: read_json("wiki-index.json"),
        rules_html: read_text("rules-cache.html"),
        mods_html: read_text("mods-catalog.html"),
    }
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

pub fn wiki_index(cache: &Path) -> Result<Value, String> {
    match get_json("/wiki/api/index?lang=ru") {
        Ok(value) => {
            if let Ok(bytes) = serde_json::to_vec(&value) {
                let _ = fs::write(cache, bytes);
            }
            Ok(value)
        }
        Err(error) => fs::read(cache)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or(error),
    }
}

pub fn wiki_page(slug: &str) -> Result<Value, String> {
    if slug.is_empty() || !slug.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') {
        return Err("Такой статьи нет".into());
    }
    get_json(&format!("/wiki/api/page?p={slug}&lang=ru"))
}

fn embed_url(path: &str) -> Result<Option<String>, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().unwrap().get(path).cloned() {
        return Ok(Some(hit));
    }

    let url = format!("{SITE}{path}");
    let response = match agent().head(&url).call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(405, _)) => agent().get(&url).call().map_err(|error| error.to_string())?,
        Err(error) => return Err(error.to_string()),
    };
    let allowed = frame_allowed(response.header("Content-Security-Policy"));
    if allowed {
        cache.lock().unwrap().insert(path.to_string(), url.clone());
        Ok(Some(url))
    } else {
        Ok(None)
    }
}

/// Адрес карты для вкладки, если сайт уже разрешил лаунчеру её встраивать. Иначе карта откроется отдельным окном.
pub fn map_embed_url() -> Result<Option<String>, String> {
    embed_url("/map?embed=launcher")
}

/// Адрес косметики с 3D-вьюером для вкладки лаунчера.
pub fn cosmetics_embed_url() -> Result<Option<String>, String> {
    embed_url("/cosmetics?embed=launcher")
}

fn frame_allowed(policy: Option<&str>) -> bool {
    policy.unwrap_or_default().split(';').any(|directive| {
        let mut parts = directive.split_whitespace();
        parts.next() == Some("frame-ancestors")
            && parts.any(|source| source == "tauri://localhost" || source == "http://tauri.localhost")
    })
}

/// У правил пока нет API, поэтому страница читает их из обычной страницы сайта (с дисковым кэшем).
pub fn rules_page(cache: &Path) -> Result<String, String> {
    match agent().get(&format!("{SITE}/rules")).call().and_then(|resp| Ok(resp.into_string()?)) {
        Ok(html) => {
            let _ = fs::write(cache, html.as_bytes());
            Ok(html)
        }
        Err(error) => fs::read_to_string(cache).ok().filter(|s| !s.is_empty()).ok_or_else(|| error.to_string()),
    }
}

fn with_html_cache(fetched: Option<String>, cache: &Path) -> Option<ModsCatalogView> {
    if let Some(html) = fetched {
        let _ = fs::write(cache, html.as_bytes());
        return Some(ModsCatalogView { html, offline: false });
    }
    let html = fs::read_to_string(cache).ok()?;
    Some(ModsCatalogView { html, offline: true })
}

/// Каталог модов сервера с сайта (кэшируется на диск для офлайна).
pub fn mods_catalog(cache: &Path) -> Option<ModsCatalogView> {
    let fetched = agent()
        .get(&format!("{SITE}/mods"))
        .call()
        .ok()
        .and_then(|resp| resp.into_string().ok())
        .filter(|body| body.contains("vsm-group"));
    with_html_cache(fetched, cache)
}

/// Область сайта остаётся на сайте: всё остальное открывает браузер игрока.
pub fn is_site_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "about" | "blob" | "data" => true,
        "https" => url.host_str() == SITE.strip_prefix("https://"),
        _ => false,
    }
}

/// В браузер уходят только обычные веб-ссылки: текст статьи не должен запускать что-то ещё.
pub fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[cfg(test)]
mod tests {
    #[test]
    fn map_frame_needs_launcher_in_frame_ancestors() {
        assert!(super::frame_allowed(Some("frame-ancestors tauri://localhost http://tauri.localhost")));
        assert!(super::frame_allowed(Some("default-src 'self'; frame-ancestors http://tauri.localhost")));
        assert!(!super::frame_allowed(Some("frame-ancestors 'self'")));
        assert!(!super::frame_allowed(Some("default-src tauri://localhost")));
        assert!(!super::frame_allowed(None));
    }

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
    fn fresh_mods_catalog_updates_cache_and_is_used_offline() {
        let dir = tempdir().unwrap();
        let cache = dir.path().join("mods.html");
        let fresh = with_html_cache(Some("<section class=\"vsm-group\"></section>".into()), &cache).unwrap();
        assert!(!fresh.offline);
        let offline = with_html_cache(None, &cache).unwrap();
        assert!(offline.offline);
        assert!(offline.html.contains("vsm-group"));
    }

    #[test]
    fn only_web_links_can_be_opened() {
        assert!(is_web_url("https://mods.vintagestory.at/x"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("javascript:alert(1)"));
    }

    #[test]
    fn wiki_slug_cannot_change_the_request() {
        for bad in ["", "a&lang=en", "../x", "a b", "a/b"] {
            assert!(wiki_page(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn site_window_stays_on_site() {
        let allowed = |url: &str| is_site_url(&url.parse().unwrap());
        assert!(allowed("https://alegacy.online/wiki/page?x=1"));
        assert!(allowed("about:blank"));
        assert!(!allowed("https://alegacy.online.evil.example/wiki"));
        assert!(!allowed("http://alegacy.online/wiki"));
        assert!(!allowed("https://discord.gg/invite"));
        assert!(!allowed("file:///etc/passwd"));
    }
}
