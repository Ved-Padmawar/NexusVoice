//! Preferences shared by the main window and the pill.

use tauri::State;

use crate::audio::meeting_capture::system_audio_supported;
use crate::mirror::Committed;
use crate::models::catalog;
use crate::settings::{AppTheme, PillSetting, Settings};

use super::error::ApiError;

#[tauri::command]
#[specta::specta]
pub fn set_pill_setting(
    settings: State<'_, Settings>,
    change: PillSetting,
) -> Result<Committed, ApiError> {
    Ok(settings.set_pill(change)?)
}

#[tauri::command]
#[specta::specta]
pub fn set_theme(settings: State<'_, Settings>, theme: AppTheme) -> Result<Committed, ApiError> {
    Ok(settings.set_theme(theme)?)
}

#[tauri::command]
#[specta::specta]
pub fn set_meeting_diarizer(
    settings: State<'_, Settings>,
    id: String,
) -> Result<Committed, ApiError> {
    let entry = catalog::find_diarizer(&id)
        .ok_or_else(|| ApiError::new("invalid_input", "That speaker model doesn't exist."))?;
    Ok(settings.set_diarizer(entry)?)
}

#[tauri::command]
#[specta::specta]
pub fn set_meeting_system_audio(
    settings: State<'_, Settings>,
    on: bool,
) -> Result<Committed, ApiError> {
    if on && !system_audio_supported() {
        return Err(ApiError::new(
            "unsupported",
            "Recording the computer's sound isn't supported on this system.",
        ));
    }
    Ok(settings.set_meeting_system_audio(on)?)
}

#[tauri::command]
#[specta::specta]
pub fn set_meeting_summary(settings: State<'_, Settings>, on: bool) -> Result<Committed, ApiError> {
    Ok(settings.set_meeting_summary(on)?)
}

#[tauri::command]
#[specta::specta]
pub fn set_meeting_keep_audio(
    settings: State<'_, Settings>,
    on: bool,
) -> Result<Committed, ApiError> {
    Ok(settings.set_meeting_keep_audio(on)?)
}
