//! Обновление самого лаунчера. Подпись проверяется при скачивании, а ставится файл только по нажатию игрока.

use tauri::AppHandle;
use tauri_plugin_updater::{Error, Update, UpdaterExt};

pub type Ready = (Update, Vec<u8>);

pub async fn fetch(app: &AppHandle) -> Result<Option<Ready>, Error> {
    let Some(update) = app.updater()?.check().await? else {
        return Ok(None);
    };
    let bytes = update.download(|_, _| {}, || {}).await?;
    Ok(Some((update, bytes)))
}
