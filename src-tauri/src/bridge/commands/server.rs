//! Transcribing on another PC, and transcribing for others.

use tauri::{AppHandle, Manager};

use crate::host::Host;
use crate::mirror::Committed;
use crate::server::{announce_language, Server};
use crate::settings::Settings;

use super::error::ApiError;

/// Check that the server answers, then save it and transcribe there. No
/// `api_key` keeps the one saved for that address.
#[tauri::command]
pub async fn connect_server(
    app: AppHandle,
    address: String,
    api_key: Option<String>,
) -> Result<Committed, ApiError> {
    let address = address.trim().to_string();
    let api_key = if let Some(key) = api_key {
        key.trim().to_string()
    } else {
        let address = address.clone();
        with_settings(&app, move |settings| settings.server_key(&address)).await?
    };
    Server::check(&address, &api_key)
        .await
        .map_err(|message| ApiError::new("connection_failed", message))?;
    let (committed, reset) = with_settings(&app, move |settings| {
        settings.save_server(&address, &api_key)
    })
    .await?
    .map_err(|message| ApiError::new("settings_error", message))?;
    announce_language(&app, reset);
    Server::follow_settings(&app);
    Host::follow_settings(&app);
    Ok(committed)
}

/// Transcribe on the saved server, or on this PC again.
#[tauri::command]
pub async fn set_server_enabled(app: AppHandle, enabled: bool) -> Result<Committed, ApiError> {
    let (committed, reset) =
        with_settings(&app, move |settings| settings.set_server_enabled(enabled)).await??;
    announce_language(&app, reset);
    Server::follow_settings(&app);
    Host::follow_settings(&app);
    Ok(committed)
}

/// Transcribe for other devices, or stop.
#[tauri::command]
pub async fn set_sharing(app: AppHandle, enabled: bool) -> Result<Committed, ApiError> {
    let committed = with_settings(&app, move |settings| settings.set_sharing(enabled)).await??;
    Host::follow_settings(&app);
    Ok(committed)
}

/// Off the async runtime: the settings file and the credential store block.
async fn with_settings<T: Send + 'static>(
    app: &AppHandle,
    run: impl FnOnce(&Settings) -> T + Send + 'static,
) -> Result<T, ApiError> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || run(&app.state::<Settings>()))
        .await
        .map_err(|e| ApiError::new("settings_error", e.to_string()))
}
