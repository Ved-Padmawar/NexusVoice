//! Preferences that don't belong to another domain.

use tauri::{AppHandle, State};

use crate::mirror::Committed;
use crate::settings::{PillSetting, Settings};
use crate::text::cleanup::Cleanup;

use super::error::ApiError;

#[tauri::command]
pub fn set_pill_setting(
    settings: State<'_, Settings>,
    change: PillSetting,
) -> Result<Committed, ApiError> {
    Ok(settings.set_pill(change)?)
}

/// Turning it on, also again, downloads its model if it isn't there. Turning
/// it off stops that.
#[tauri::command]
pub fn set_clean_speech(
    app: AppHandle,
    settings: State<'_, Settings>,
    clean: bool,
) -> Result<Committed, ApiError> {
    let committed = settings.set_clean_speech(clean)?;
    Cleanup::follow_setting(&app);
    Ok(committed)
}

#[tauri::command]
pub fn set_learn_words(settings: State<'_, Settings>, learn: bool) -> Result<Committed, ApiError> {
    Ok(settings.set_learn_words(learn)?)
}

#[tauri::command]
pub fn delete_cleanup_model(
    settings: State<'_, Settings>,
    cleanup: State<'_, Cleanup>,
) -> Result<Committed, ApiError> {
    if settings.clean_speech() {
        return Err(ApiError::new("in_use", "Turn off Clean up speech first."));
    }
    Ok(cleanup.delete()?)
}
