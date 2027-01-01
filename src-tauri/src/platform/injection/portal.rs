//! Typing through xdg-desktop-portal, the sanctioned Wayland input path.
//!
//! Needs no helper binary and no `/dev/uinput` access — the compositor types on
//! our behalf once the user approves. The session is held open for the life of
//! the process, and the token it leaves restores it in the next one, so approval
//! is asked for once.

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use ashpd::desktop::remote_desktop::{
    DeviceType, KeyState, NotifyKeyboardKeysymOptions, RemoteDesktop, SelectDevicesOptions,
    StartOptions,
};
use ashpd::desktop::{PersistMode, Session};
use ashpd::enumflags2::BitFlags;
use futures_util::StreamExt;
use tokio::sync::Mutex;

use crate::settings::Settings;

struct PortalSession {
    proxy: RemoteDesktop,
    session: Session<RemoteDesktop>,
}

/// What the user answered to the typing prompt.
enum Access {
    Unasked,
    Refused,
    Granted(Arc<PortalSession>),
}

static ACCESS: Mutex<Access> = Mutex::const_new(Access::Unasked);

/// How long the desktop takes to close its prompt and give the keyboard back.
/// Nothing tells when it has; keys sent before are lost.
const PROMPT_CLOSES: Duration = Duration::from_secs(1);

/// The portal session is not safe to drive concurrently.
static TYPING: Mutex<()> = Mutex::const_new(());

/// Without a token the desktop asks the user. The lock is held while it does.
pub fn asks_permission(settings: &Settings) -> bool {
    settings.portal_token().is_none()
        && ACCESS
            .try_lock()
            .map_or(true, |access| matches!(*access, Access::Unasked))
}

async fn connect(settings: &Settings) -> Option<Arc<PortalSession>> {
    let asks = settings.portal_token().is_none();
    let proxy = RemoteDesktop::new()
        .await
        .map_err(|e| log::debug!("portal unavailable: {e}"))
        .ok()?;

    #[allow(clippy::default_trait_access)]
    let session = proxy
        .create_session(Default::default())
        .await
        .map_err(|e| log::debug!("portal session failed: {e}"))
        .ok()?;

    proxy
        .select_devices(
            &session,
            SelectDevicesOptions::default()
                .set_devices(BitFlags::from(DeviceType::Keyboard))
                .set_persist_mode(PersistMode::ExplicitlyRevoked)
                .set_restore_token(settings.portal_token().as_deref()),
        )
        .await
        .map_err(|e| log::debug!("portal device selection failed: {e}"))
        .ok()?;

    let granted = proxy
        .start(&session, None, StartOptions::default())
        .await
        .map_err(|e| log::debug!("portal start failed: {e}"))
        .ok()?
        .response()
        .map_err(|e| log::debug!("portal permission denied: {e}"))
        .ok()?;
    // A token works once; each start gives the next.
    if let Err(e) = settings.set_portal_token(granted.restore_token().map(str::to_owned)) {
        log::warn!("could not save the typing permission: {e}");
    }

    if asks {
        tokio::time::sleep(PROMPT_CLOSES).await;
    }

    log::info!("using xdg-desktop-portal for text injection");
    let granted = Arc::new(PortalSession { proxy, session });
    tauri::async_runtime::spawn(forget_when_closed(Arc::clone(&granted)));
    Some(granted)
}

/// The user can end the session from the desktop's panel. The next paste then
/// starts another.
async fn forget_when_closed(granted: Arc<PortalSession>) {
    match granted.session.receive_closed().await {
        Ok(closed) => {
            pin!(closed).next().await;
            *ACCESS.lock().await = Access::Unasked;
        }
        Err(e) => log::warn!("the end of the typing session will go unnoticed: {e}"),
    }
}

async fn session(settings: &Settings) -> Option<Arc<PortalSession>> {
    let mut access = ACCESS.lock().await;
    if matches!(*access, Access::Unasked) {
        *access = connect(settings)
            .await
            .map_or(Access::Refused, Access::Granted);
    }
    match &*access {
        Access::Granted(session) => Some(Arc::clone(session)),
        Access::Unasked | Access::Refused => None,
    }
}

pub async fn available(settings: &Settings) -> bool {
    session(settings).await.is_some()
}

/// Sends Ctrl+V. Pairs with a clipboard write, which is far quicker than
/// typing a long transcript one keysym at a time.
///
/// # Errors
/// Returns an error when the portal is unavailable or the chord is rejected.
pub async fn send_paste_chord(settings: &Settings) -> Result<(), String> {
    const CTRL: i32 = 0xffe3;
    const V: i32 = 0x0076;

    let session = session(settings)
        .await
        .ok_or_else(|| "desktop portal unavailable".to_string())?;

    let _guard = TYPING.lock().await;
    for (keysym, state) in [
        (CTRL, KeyState::Pressed),
        (V, KeyState::Pressed),
        (V, KeyState::Released),
        (CTRL, KeyState::Released),
    ] {
        session
            .proxy
            .notify_keyboard_keysym(
                &session.session,
                keysym,
                state,
                NotifyKeyboardKeysymOptions::default(),
            )
            .await
            .map_err(|e| format!("portal paste chord failed: {e}"))?;
    }
    Ok(())
}

/// # Errors
/// Returns an error when the portal is unavailable or a keystroke is rejected.
pub async fn type_text(settings: &Settings, text: &str) -> Result<(), String> {
    let session = session(settings)
        .await
        .ok_or_else(|| "desktop portal unavailable".to_string())?;

    let _guard = TYPING.lock().await;
    for ch in text.chars() {
        let keysym = keysym_for(ch);
        for state in [KeyState::Pressed, KeyState::Released] {
            session
                .proxy
                .notify_keyboard_keysym(
                    &session.session,
                    keysym,
                    state,
                    NotifyKeyboardKeysymOptions::default(),
                )
                .await
                .map_err(|e| format!("portal typing failed: {e}"))?;
        }
    }
    Ok(())
}

/// Latin-1 maps to its own codepoint; above that, the Unicode offset X11 and
/// the portal both understand.
#[allow(clippy::cast_possible_wrap)]
fn keysym_for(ch: char) -> i32 {
    let code = ch as u32;
    if code < 0x100 {
        code as i32
    } else {
        (0x0100_0000 + code) as i32
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/platform/injection/portal.rs"]
mod tests;
