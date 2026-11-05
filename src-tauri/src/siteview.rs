//! Пока сайт не разрешил встраивать карту во вкладку, она открывается отдельным окном.
//! Команды лаунчера там недоступны: адрес не локальный.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

use crate::news;

const LABEL: &str = "site-map";

/// Убирает шапку и подвал сайта. Если на сайте поменяются блоки, они просто снова станут видны.
const EMBED_SCRIPT: &str = r#"
(() => {
  const style = document.createElement('style');
  style.textContent = `
    #al-page-loader, #home-play-modal, nav.navbar-top-new, .color-overlay, .language-dropdown,
    .logo-ds-flex, .coldfire-navbar-menu, .top-container, .footer-spacer, .footer { display: none !important; }
    html, body { background: #140b0d !important; }
    body { margin-top: 0 !important; padding-top: 16px !important; }
  `;
  (document.head || document.documentElement).appendChild(style);
})();
"#;

pub fn open_map(app: &AppHandle) -> Result<(), String> {
    let text = |error: tauri::Error| error.to_string();
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        return window.set_focus().map_err(text);
    }
    let url = format!("{}/map", news::SITE).parse().map_err(|_| "Неверный адрес карты".to_string())?;
    let opener = app.clone();
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
        .title("Alegacy: карта")
        .inner_size(1240.0, 820.0)
        .min_inner_size(800.0, 600.0)
        .initialization_script(EMBED_SCRIPT)
        .on_navigation(move |url| {
            if news::is_site_url(url) {
                return true;
            }
            if news::is_web_url(url.as_str()) {
                let _ = opener.opener().open_url(url.as_str(), None::<&str>);
            }
            false
        })
        .build()
        .map_err(text)?;
    Ok(())
}
