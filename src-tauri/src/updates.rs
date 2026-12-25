//! Обновление самого лаунчера.
//!
//! Проверка `latest.json` занимает доли секунды и сразу сообщает интерфейсу о новой версии,
//! затем файл скачивается в фоне с прогрессом и проверкой подписи, а ставится только по нажатию игрока.

use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Instant,
};
use tauri::AppHandle;
use tauri_plugin_updater::{Error, Update, UpdaterExt};

pub type Ready = (Update, Vec<u8>);

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    /// `"idle" | "checking" | "up_to_date" | "downloading" | "ready" | "installing" | "error"`
    pub phase: &'static str,
    pub version: Option<String>,
    pub downloaded: u64,
    pub total: u64,
    pub error: Option<String>,
}

impl UpdateStatus {
    pub fn idle() -> Self {
        Self { phase: "idle", ..Default::default() }
    }

    pub fn checking() -> Self {
        Self { phase: "checking", ..Default::default() }
    }

    pub fn up_to_date() -> Self {
        Self { phase: "up_to_date", ..Default::default() }
    }

    pub fn downloading(version: String, downloaded: u64, total: u64) -> Self {
        Self { phase: "downloading", version: Some(version), downloaded, total, error: None }
    }

    pub fn ready(version: String, total: u64) -> Self {
        Self { phase: "ready", version: Some(version), downloaded: total, total, error: None }
    }

    pub fn installing(version: String) -> Self {
        Self { phase: "installing", version: Some(version), ..Default::default() }
    }

    #[cfg_attr(debug_assertions, allow(dead_code))]
    pub fn error(version: Option<String>, message: impl Into<String>) -> Self {
        Self { phase: "error", version, error: Some(message.into()), ..Default::default() }
    }
}

#[cfg_attr(debug_assertions, allow(dead_code))]
pub async fn fetch<F>(app: &AppHandle, on_state: F) -> Result<Option<Ready>, Error>
where
    F: Fn(UpdateStatus) + Send + Sync + 'static,
{
    let updater = app
        .updater_builder()
        .header("Cache-Control", "no-cache")?
        .build()?;
    let Some(update) = updater.check().await? else {
        return Ok(None);
    };
    let version = update.version.clone();
    on_state(UpdateStatus::downloading(version.clone(), 0, 0));

    let downloaded = AtomicU64::new(0);
    let last_emit = Mutex::new(Instant::now());
    let ver_chunk = version.clone();
    let bytes = update
        .download(
            move |chunk_len, content_len| {
                let done = downloaded.fetch_add(chunk_len as u64, Ordering::Relaxed) + chunk_len as u64;
                let total = content_len.unwrap_or(0);
                let mut guard = last_emit.lock().unwrap();
                if guard.elapsed().as_millis() >= 120 || (total > 0 && done >= total) {
                    *guard = Instant::now();
                    drop(guard);
                    on_state(UpdateStatus::downloading(ver_chunk.clone(), done, total));
                }
            },
            || {},
        )
        .await?;
    Ok(Some((update, bytes)))
}
