//! Transcribing on another PC, and transcribing for others.

use serde::Deserialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::host::{self, Host};
use crate::mirror::Committed;
use crate::models::language::announce_language;
use crate::server::Server;
use crate::settings::server::ServerIcon;
use crate::settings::Settings;

use super::error::ApiError;

/// A server as the user entered it.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerDraft {
    /// The saved server it changes; `None` adds one.
    pub id: Option<u32>,
    /// Empty takes the name of that computer.
    pub name: String,
    pub icon: ServerIcon,
    pub address: String,
    /// `None` keeps the one saved for that address.
    pub api_key: Option<String>,
}

/// Save a server; a new one also transcribes from then on. It must answer
/// first, unless only its name or icon changed.
#[tauri::command]
pub async fn save_server(app: AppHandle, draft: ServerDraft) -> Result<Committed, ApiError> {
    let ServerDraft {
        id,
        name,
        icon,
        address,
        ..
    } = draft;
    let (name, address) = (name.trim().to_string(), address.trim().to_string());
    let typed_key = draft
        .api_key
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty());
    let settings = app.state::<Settings>();
    // A key only ever goes to the address it was saved for.
    let same = id
        .and_then(|id| settings.saved_server(id))
        .filter(|server| server.address == address);
    let api_key = match (typed_key, same) {
        (None, Some(server)) if !name.is_empty() => {
            let relabel = move |settings: &Settings| settings.relabel_server(server.id, name, icon);
            return Ok(with_settings(&app, relabel).await??);
        }
        (None, Some(server)) => {
            with_settings(&app, move |settings| settings.server_key(&server)).await?
        }
        (typed_key, _) => typed_key,
    };
    let computer = Server::check(&address, api_key.as_deref())
        .await
        .map_err(|message| ApiError::new("connection_failed", message))?;
    let name = if name.is_empty() { computer } else { name };
    let (committed, reset) = with_settings(&app, move |settings| {
        settings.save_server(id, &name, icon, &address, api_key.as_deref())
    })
    .await?
    .map_err(|message| ApiError::new("settings_error", message))?;
    if id.is_none_or(|id| settings.is_using(id)) {
        follow(&app, reset);
    }
    Ok(committed)
}

/// Forget a saved server. This PC transcribes again if that one did.
#[tauri::command]
pub async fn remove_server(app: AppHandle, id: u32) -> Result<Committed, ApiError> {
    let was_used = app.state::<Settings>().is_using(id);
    let (committed, reset) = with_settings(&app, move |settings| settings.remove_server(id))
        .await?
        .map_err(|message| ApiError::new("settings_error", message))?;
    if was_used {
        follow(&app, reset);
    }
    Ok(committed)
}

/// Transcribe on a saved server, or on this PC.
#[tauri::command]
pub async fn use_server(app: AppHandle, id: Option<u32>) -> Result<Committed, ApiError> {
    let (committed, reset) = with_settings(&app, move |settings| settings.use_server(id)).await??;
    follow(&app, reset);
    Ok(committed)
}

/// Transcribe for other devices, or stop. Starting takes transcribing back to
/// this PC.
#[tauri::command]
pub async fn set_sharing(app: AppHandle, enabled: bool) -> Result<Committed, ApiError> {
    let leaves_server = enabled && app.state::<Settings>().uses_server();
    let (committed, reset) =
        with_settings(&app, move |settings| settings.set_sharing(enabled)).await??;
    if leaves_server {
        follow(&app, reset);
    } else {
        Host::follow_settings(&app);
    }
    Ok(committed)
}

/// Whether other devices need the API key.
#[tauri::command]
pub async fn set_key_required(app: AppHandle, required: bool) -> Result<Committed, ApiError> {
    let committed =
        with_settings(&app, move |settings| settings.set_key_required(required)).await??;
    Host::follow_settings(&app);
    Ok(committed)
}

/// Replace the API key, which every other device then has to enter.
#[tauri::command]
pub async fn renew_host_key(app: AppHandle) -> Result<(), ApiError> {
    with_settings(&app, |settings| {
        settings.replace_host_key(&host::new_api_key()?)
    })
    .await?
    .map_err(|message| ApiError::new("settings_error", message))?;
    Host::follow_settings(&app);
    Ok(())
}

/// Act on a change of who transcribes, here and for others.
fn follow(app: &AppHandle, language_reset: bool) {
    announce_language(app, language_reset);
    Server::follow_settings(app);
    Host::follow_settings(app);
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
