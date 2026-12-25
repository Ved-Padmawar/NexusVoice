use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager,
};

use super::main_window;
use crate::session::Recorder;

pub fn build(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Show Dashboard", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

    // A 256px render: `default_window_icon()` is a small layer Windows upscales
    // blurrily. Embedded so dev and bundled builds resolve it the same way.
    let tray_icon = tauri::image::Image::from_bytes(include_bytes!("../../icons/tray.png"))?;

    TrayIconBuilder::new()
        .icon(tray_icon)
        .tooltip("NexusVoice")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => main_window::show(app),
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
                main_window::show(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
