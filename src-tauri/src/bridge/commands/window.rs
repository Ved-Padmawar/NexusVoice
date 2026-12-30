//! Window & shell commands: forward webview logs, open the logs folder, copy a key.

use tauri::{AppHandle, Manager, State};

use crate::data::Database;
use crate::platform::pill::{self, clickthrough::PillHitbox};
use crate::platform::{main_window, remote};
use crate::session::Recorder;

use super::error::ApiError;

/// Resolves once the database is open. A command, not an event — an event fired
/// before the webview attaches its listener would be missed, wedging startup.
#[tauri::command]
pub async fn wait_for_app_ready(db: State<'_, Database>) -> Result<(), ApiError> {
    db.pool().await?;
    Ok(())
}

/// Show the main window, now that its page has painted, unless the app was
/// started in the background. The tray opens it then.
#[tauri::command]
pub fn reveal_main_window(window: tauri::WebviewWindow) -> Result<(), ApiError> {
    let result = if remote::started_in_background() {
        main_window::hide(&window)
    } else {
        main_window::reveal(&window)
    };
    result.map_err(|e| ApiError::new("window_error", e.to_string()))
}

/// Refuse new recordings before installing an update, until `cancel_restart`.
/// Fails while a dictation is still being recorded or transcribed.
#[tauri::command]
pub fn prepare_restart(recorder: State<'_, Recorder>) -> Result<(), ApiError> {
    if recorder.hold_for_restart() {
        Ok(())
    } else {
        Err(ApiError::new(
            "recording_in_progress",
            "Finish the current dictation before restarting",
        ))
    }
}

#[tauri::command]
pub fn cancel_restart(recorder: State<'_, Recorder>) {
    recorder.release_restart();
}

/// Restart the app, unless a dictation is still being recorded or transcribed.
#[tauri::command]
pub fn relaunch_app(app: AppHandle, recorder: State<'_, Recorder>) -> Result<(), ApiError> {
    prepare_restart(recorder)?;
    app.restart()
}

/// Forward a log record from the webview into the unified backend log file,
/// so frontend errors land in the same structured log as backend events.
/// `level` is one of: error, warn, info, debug, trace (defaults to info).
#[tauri::command]
pub fn log_frontend(level: String, message: String, context: Option<String>) {
    let msg = match context {
        Some(ctx) if !ctx.is_empty() => format!("[frontend] {message} {ctx}"),
        _ => format!("[frontend] {message}"),
    };
    match level.to_ascii_lowercase().as_str() {
        "error" => log::error!(target: "frontend", "{msg}"),
        "warn" => log::warn!(target: "frontend", "{msg}"),
        "debug" => log::debug!(target: "frontend", "{msg}"),
        "trace" => log::trace!(target: "frontend", "{msg}"),
        _ => log::info!(target: "frontend", "{msg}"),
    }
}

#[tauri::command]
pub async fn open_logs_folder(app: AppHandle) -> Result<(), ApiError> {
    let logs_dir = app
        .path()
        .app_log_dir()
        .map_err(|e| ApiError::new("path_error", e.to_string()))?;
    std::fs::create_dir_all(&logs_dir).map_err(|e| ApiError::new("io_error", e.to_string()))?;
    opener::open(&logs_dir).map_err(|e| ApiError::new("open_error", e.to_string()))?;
    Ok(())
}

/// Copy a key, kept out of Windows' clipboard history and cloud sync, which a
/// webview's own copy lands in.
#[tauri::command]
pub fn copy_secret(app: AppHandle, text: String) -> Result<(), ApiError> {
    #[cfg(windows)]
    let copied = {
        use arboard::SetExtWindows;
        let _ = app;
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set().exclude_from_monitoring().text(text))
            .map_err(|e| e.to_string())
    };
    #[cfg(not(windows))]
    let copied = {
        use tauri_plugin_clipboard_manager::ClipboardExt;
        app.clipboard().write_text(text).map_err(|e| e.to_string())
    };
    copied.map_err(|e| {
        log::warn!("could not copy a key: {e}");
        ApiError::new("clipboard_error", "Could not copy to the clipboard")
    })
}

/// The pill's box in its window; clicks elsewhere pass through.
#[tauri::command]
pub fn set_pill_hitbox(hitbox: PillHitbox) {
    crate::platform::pill::clickthrough::set_hitbox(hitbox);
}

/// Resize the pill window to one of its two shapes, keeping its bottom-centre
/// fixed so the capsule stays put while the card grows above it.
#[tauri::command]
pub fn resize_pill(app: AppHandle, expanded: bool) -> Result<(), ApiError> {
    pill::window::resize(&app, expanded).map_err(|e| ApiError::new("window_error", e.to_string()))
}
