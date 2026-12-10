//! Preferences shared by the main window and the pill.

use tauri::State;

use crate::audio::meeting_capture::system_audio_supported;
use crate::mirror::Committed;
use crate::models::catalog;
use crate::settings::{AppTheme, MeetingSetting, PillSetting, Settings};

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

/// Validated here, so the settings file only ever holds a model the catalog
/// has and a capture this system can do.
#[tauri::command]
#[specta::specta]
pub fn set_meeting_setting(
    settings: State<'_, Settings>,
    change: MeetingSetting,
) -> Result<Committed, ApiError> {
    match &change {
        MeetingSetting::Diarizer(id) if catalog::find_diarizer(id).is_none() => {
            return Err(ApiError::new(
                "invalid_input",
                "That speaker model doesn't exist.",
            ));
        }
        MeetingSetting::SystemAudio(true) if !system_audio_supported() => {
            return Err(ApiError::new(
                "unsupported",
                "Recording the computer's sound isn't supported on this system.",
            ));
        }
        _ => {}
    }
    Ok(settings.set_meeting(change)?)
}
