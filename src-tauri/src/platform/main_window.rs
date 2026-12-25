//! Showing the main window, and hiding it to the tray.

use tauri::{AppHandle, Manager, Webview, WebviewWindow};

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = reveal(&window);
        let _ = window.set_focus();
    }
}

pub fn reveal(window: &WebviewWindow) -> tauri::Result<()> {
    #[cfg(windows)]
    set_low_memory(window, false);
    webview(window).show()?;
    window.show()
}

/// Hiding the window alone leaves its webview rendering, holding the memory of
/// an open window, so the webview is hidden too.
pub fn hide(window: &WebviewWindow) -> tauri::Result<()> {
    window.hide()?;
    webview(window).hide()?;
    #[cfg(windows)]
    set_low_memory(window, true);
    Ok(())
}

/// Asks `WebView2` to drop its caches while nobody sees the page. Runtimes
/// before 114 cannot, and keep them.
#[cfg(windows)]
fn set_low_memory(window: &WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows::core::Interface;

    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let asked = window.with_webview(move |webview| {
        // SAFETY: the controller is alive during this callback, on its own thread.
        let set = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.cast::<ICoreWebView2_19>())
                .and_then(|core| core.SetMemoryUsageTargetLevel(level))
        };
        if let Err(e) = set {
            log::warn!("could not set the webview's memory target: {e}");
        }
    });
    if let Err(e) = asked {
        log::warn!("could not reach the webview: {e}");
    }
}

fn webview(window: &WebviewWindow) -> &Webview {
    window.as_ref()
}

/// Closing the main window hides it to the tray.
pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if window.label() != "main" {
            return;
        }
        api.prevent_close();
        if let Some(Err(e)) = window.get_webview_window("main").map(|main| hide(&main)) {
            log::warn!("could not hide the main window: {e}");
        }
    }
}
