//! Creating the pill window and keeping it above other windows.

use tauri::{AppHandle, Manager};

use super::geometry;
use crate::sync::lock_recovering;

/// Bottom-centre the pill is pinned to. Re-read whenever it is back at capsule
/// size so dragging still moves it — re-deriving on every call drifts.
static PILL_ANCHOR: std::sync::Mutex<Option<(f64, f64)>> = std::sync::Mutex::new(None);

/// Resize the pill window to one of its two shapes, keeping its bottom-centre
/// fixed so the capsule stays put while the card grows above it.
pub fn resize(app: &AppHandle, expanded: bool) -> tauri::Result<()> {
    // Windows keeps the pill at card size; see `clickthrough`.
    if cfg!(windows) {
        return Ok(());
    }
    let Some(pill) = app.get_webview_window("pill") else {
        return Ok(());
    };
    let (width, height) = if expanded {
        geometry::card_window()
    } else {
        geometry::capsule_window()
    };
    let scale = pill.scale_factor()?;
    let pos = pill.outer_position()?.to_logical::<f64>(scale);
    let size = pill.outer_size()?.to_logical::<f64>(scale);

    let mut anchor = lock_recovering(&PILL_ANCHOR);
    let (ax, ay) = match *anchor {
        Some(a) if expanded => a,
        _ => {
            let a = (pos.x + size.width / 2.0, pos.y + size.height);
            *anchor = Some(a);
            a
        }
    };

    pill.set_size(tauri::LogicalSize::new(width, height))?;
    pill.set_position(tauri::LogicalPosition::new(ax - width / 2.0, ay - height))
}

/// Built after setup returns: two `WebView2`s initializing at once hang a first
/// launch on Windows, and the main window's is alive by then.
pub fn spawn_create(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let config = app.config();
        let Some(win_config) = config.app.windows.iter().find(|w| w.label == "pill") else {
            return;
        };
        match tauri::WebviewWindowBuilder::from_config(&app, win_config)
            .and_then(tauri::WebviewWindowBuilder::build)
        {
            Ok(pill) => place(&app, &pill),
            Err(e) => log::error!("failed to create pill window: {e}"),
        }
    });
}

fn place(app: &AppHandle, pill: &tauri::WebviewWindow) {
    // Windows never resizes the pill; see clickthrough.
    #[cfg(windows)]
    let (pill_w, pill_h) = {
        super::clickthrough::spawn(app.clone());
        geometry::card_window()
    };
    #[cfg(not(windows))]
    let (pill_w, pill_h) = {
        let _ = app;
        geometry::capsule_window()
    };
    let _ = pill.set_size(tauri::LogicalSize::new(pill_w, pill_h));
    // Centered horizontally, near the bottom of the primary monitor.
    if let Some(monitor) = pill.primary_monitor().ok().flatten() {
        let screen = monitor.size();
        let scale = monitor.scale_factor();
        let margin = 72.0;
        let logical_w = f64::from(screen.width) / scale;
        let logical_h = f64::from(screen.height) / scale;
        #[allow(clippy::cast_possible_truncation)] // pixel coords fit i32
        let x = ((logical_w - pill_w) / 2.0) as i32;
        #[allow(clippy::cast_possible_truncation)]
        let y = (logical_h - pill_h - margin) as i32;
        let _ = pill.set_position(tauri::LogicalPosition::new(x, y));
    }
    let _ = pill.set_skip_taskbar(true);
    let _ = pill.show();
}

/// Windows demotes always-on-top windows when another window gains focus.
/// macOS and Linux keep the flag sticky.
#[cfg(windows)]
pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::Focused(true) = event {
        if window.label() != "pill" {
            if let Some(pill) = window.app_handle().get_webview_window("pill") {
                promote(&pill);
                let _ = pill.show();
            }
        }
    }
}

/// Windows also demotes it for fullscreen apps, Alt+Tab cycling and
/// virtual-desktop switches, none of which focus one of our windows.
#[cfg(windows)]
pub fn spawn_keep_on_top(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut iv = tokio::time::interval(std::time::Duration::from_secs(2));
        iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            iv.tick().await;
            if let Some(pill) = app.get_webview_window("pill") {
                if !pill.is_visible().unwrap_or(true) {
                    let _ = pill.show();
                }
                promote(&pill);
            }
        }
    });
}

/// Tauri must toggle the flag to re-promote a window already marked always-on-top.
#[cfg(windows)]
fn promote(pill: &tauri::WebviewWindow) {
    let _ = pill.set_always_on_top(false);
    let _ = pill.set_always_on_top(true);
}
