//! Puts `nexusvoice` on the user's PATH. The folder added holds only
//! `nexusvoice.cmd`: terminals don't wait for a windowed program, but they do
//! for a script that runs one.

use windows::core::w;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};
use windows_registry::{Type, Value, CURRENT_USER};

const TELL_TIMEOUT_MS: u32 = 1000;

pub fn set(wanted: bool) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = program.with_file_name("bin");
    let dir = dir
        .to_str()
        .ok_or("The install folder has no valid name.")?;
    edit(dir, wanted).map_err(|e| format!("Couldn't change PATH: {e}"))
}

fn edit(dir: &str, wanted: bool) -> windows_registry::Result<()> {
    let environment = CURRENT_USER.create("Environment")?;
    let (path, ty) = match environment.get_value("Path") {
        Ok(value) => {
            let ty = value.ty();
            (String::try_from(value)?, ty)
        }
        Err(e) if e.code().0 == ERROR_FILE_NOT_FOUND.to_hresult().0 => {
            (String::new(), Type::ExpandString)
        }
        Err(e) => return Err(e),
    };
    let changed = with_dir(&path, dir, wanted);
    if changed == path {
        return Ok(());
    }
    let mut value = Value::from(changed.as_str());
    value.set_ty(ty);
    environment.set_value("Path", &value)?;
    // So that terminals opened from now on see it.
    // SAFETY: the string is static, and the call is over before it returns.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            TELL_TIMEOUT_MS,
            None,
        );
    }
    Ok(())
}

/// `path` with or without `dir`; the rest stays as it is.
fn with_dir(path: &str, dir: &str, wanted: bool) -> String {
    let is_dir = |entry: &str| entry.trim_end_matches('\\').eq_ignore_ascii_case(dir);
    if wanted == path.split(';').any(is_dir) {
        return path.to_string();
    }
    if !wanted {
        let kept: Vec<_> = path.split(';').filter(|entry| !is_dir(entry)).collect();
        return kept.join(";");
    }
    if path.is_empty() {
        return dir.to_string();
    }
    format!("{path};{dir}")
}

#[cfg(test)]
#[path = "../../tests/unit/cli/path.rs"]
mod tests;
