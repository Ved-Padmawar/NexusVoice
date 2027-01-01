//! Reading the text field another app has focused, through the accessibility
//! interface screen readers use.
//!
//! Best effort: many controls expose no text. A field that cannot be read
//! or holds a password is no field at all here. Every call can wait on the other
//! app, so none belongs on a thread others wait for.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub use linux::Field;
#[cfg(target_os = "windows")]
pub use windows::Field;

/// How much of a long text is read: its end, where people write.
#[cfg(any(target_os = "windows", target_os = "linux"))]
const MAX_CHARS: i32 = 50_000;

/// macOS would need its own accessibility permission and path.
#[cfg(target_os = "macos")]
pub struct Field;

#[cfg(target_os = "macos")]
impl Field {
    pub fn focused() -> Option<Self> {
        None
    }

    pub fn text(&self) -> Option<String> {
        None
    }
}
