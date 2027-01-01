//! The pill window is always big enough for the card: resizing a visible
//! `WebView2` window flashes a blank frame, and GTK reports a moved window's
//! place late. So it ignores the mouse everywhere but the pill's box, which the
//! webview reports. Linux takes that box as the window's input shape.

#[cfg(not(target_os = "linux"))]
use std::sync::Mutex;

use serde::Deserialize;

#[cfg(not(target_os = "linux"))]
use crate::sync::lock_recovering;

/// The pill's box in CSS pixels, relative to the window's client area.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, specta::Type)]
pub struct PillHitbox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[cfg(not(target_os = "linux"))]
static HITBOX: Mutex<Option<PillHitbox>> = Mutex::new(None);

#[cfg(not(target_os = "linux"))]
pub fn set_hitbox(_: &tauri::WebviewWindow, hitbox: PillHitbox) {
    *lock_recovering(&HITBOX) = Some(hitbox);
}

#[cfg(target_os = "linux")]
pub fn set_hitbox(pill: &tauri::WebviewWindow, hitbox: PillHitbox) {
    use gtk::cairo::{RectangleInt, Region};
    use gtk::prelude::WidgetExt;

    #[allow(clippy::cast_possible_truncation)] // pill sizes fit i32
    let shape = RectangleInt::new(
        hitbox.x.floor() as i32,
        hitbox.y.floor() as i32,
        hitbox.width.ceil() as i32,
        hitbox.height.ceil() as i32,
    );
    let window = pill.clone();
    let shaped = pill.run_on_main_thread(move || match window.gtk_window() {
        Ok(window) => window.input_shape_combine_region(Some(&Region::create_rectangle(&shape))),
        Err(e) => log::warn!("the pill has no GTK window: {e}"),
    });
    if let Err(e) = shaped {
        log::warn!("could not shape the pill's clicks: {e}");
    }
}

/// `origin` and `cursor` are physical pixels.
#[cfg_attr(not(windows), allow(dead_code))]
fn contains(hitbox: PillHitbox, origin: (f64, f64), scale: f64, cursor: (f64, f64)) -> bool {
    let left = origin.0 + hitbox.x * scale;
    let top = origin.1 + hitbox.y * scale;
    (left..left + hitbox.width * scale).contains(&cursor.0)
        && (top..top + hitbox.height * scale).contains(&cursor.1)
}

/// Tauri's own getter waits on the main thread.
#[cfg(windows)]
fn cursor() -> Option<(f64, f64)> {
    let mut point = windows::Win32::Foundation::POINT::default();
    // SAFETY: only writes the point it is given.
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&raw mut point) }.ok()?;
    Some((f64::from(point.x), f64::from(point.y)))
}

/// Until the webview reports a box, the whole window lets clicks through.
#[cfg(windows)]
pub fn spawn(app: tauri::AppHandle) {
    use std::time::{Duration, Instant};
    use tauri::Manager;

    /// How often the mouse is checked while it moves, and once it has rested.
    const TRACKING: Duration = Duration::from_millis(16);
    const RESTING: Duration = Duration::from_millis(100);
    const REST_AFTER: Duration = Duration::from_secs(1);

    tauri::async_runtime::spawn(async move {
        let mut ignoring = None;
        let mut checked = None;
        let mut moved_at = Instant::now();
        loop {
            let resting = moved_at.elapsed() >= REST_AFTER;
            tokio::time::sleep(if resting { RESTING } else { TRACKING }).await;
            let hitbox = *lock_recovering(&HITBOX);
            let (Some(hitbox), Some(cursor)) = (hitbox, cursor()) else {
                continue;
            };
            // Asking the window waits on the main thread, so an idle desktop
            // must not ask.
            if checked == Some((hitbox, cursor)) {
                continue;
            }
            moved_at = Instant::now();
            let Some(pill) = app.get_webview_window("pill") else {
                continue;
            };
            let (Ok(origin), Ok(scale)) = (pill.inner_position(), pill.scale_factor()) else {
                continue;
            };
            let over = contains(
                hitbox,
                (f64::from(origin.x), f64::from(origin.y)),
                scale,
                cursor,
            );
            if ignoring != Some(!over) {
                if pill.set_ignore_cursor_events(!over).is_err() {
                    continue;
                }
                ignoring = Some(!over);
            }
            checked = Some((hitbox, cursor));
        }
    });
}

#[cfg(test)]
#[path = "../../../tests/unit/platform/pill/clickthrough.rs"]
mod tests;
