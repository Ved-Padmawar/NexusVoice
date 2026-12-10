use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

use crate::models::cache::EngineCache;
use crate::session::Recorder;

/// Bring a window to the front, from the tray or minimized.
fn raise(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.unminimize()?;
    window.show()?;
    window.set_focus()
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(Err(e)) = app.get_webview_window("main").map(|window| raise(&window)) {
        log::error!("failed to show the main window: {e}");
    }
}

/// Show and focus the meetings window, creating it on first use. Creating a
/// window from the event loop's thread deadlocks on Windows, so call this
/// from an async task.
pub fn show_meetings_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("meetings") {
        return raise(&window);
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "meetings")
        .ok_or(tauri::Error::WindowNotFound)?;
    raise(&tauri::WebviewWindowBuilder::from_config(app, config)?.build()?)
}

pub fn build(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Show Dashboard", true, None::<&str>)?;
    let meetings_item = MenuItem::with_id(app, "meetings", "Meetings", true, None::<&str>)?;
    let unload_item = MenuItem::with_id(app, "unload", "Unload speech model", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &meetings_item, &unload_item, &quit_item])?;

    // A 256px render: `default_window_icon()` is a small layer Windows upscales
    // blurrily. Embedded so dev and bundled builds resolve it the same way.
    let tray_icon = tauri::image::Image::from_bytes(include_bytes!("../../icons/tray.png"))?;

    TrayIconBuilder::new()
        .icon(tray_icon)
        .tooltip("NexusVoice")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "meetings" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = show_meetings_window(&app) {
                        log::error!("failed to open the meetings window: {e}");
                    }
                });
            }
            "unload" => {
                if app.state::<EngineCache>().unload_unless_recording() {
                    log::info!("unloaded the speech model from the tray");
                } else {
                    log::info!("kept the speech model loaded: a recording is using it");
                }
            }
            "quit" => {
                app.state::<Recorder>().shutdown();
                let app_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    app_handle.exit(0);
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
