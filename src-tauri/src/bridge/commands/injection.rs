//! Text injection status and the paste preference. Pasting itself happens in finalize.

use tauri::{AppHandle, State};

use super::error::ApiError;
use crate::mirror::Committed;
use crate::platform::injection::InjectionStatus;
use crate::settings::{PasteMode, Settings};

/// Linux-only; the clipboard platforms have nothing to configure.
#[tauri::command]
pub async fn get_injection_status(app: AppHandle) -> InjectionStatus {
    InjectionStatus::detect(&app).await
}

#[tauri::command]
pub fn set_paste_mode(
    settings: State<'_, Settings>,
    mode: PasteMode,
) -> Result<Committed, ApiError> {
    Ok(settings.set_paste_mode(mode)?)
}
