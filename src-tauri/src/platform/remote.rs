//! Command-line flags: dictation triggers for sessions where a global hotkey
//! cannot work, and [`SERVE`].
//!
//! Wayland compositors own key grabs, so `tauri-plugin-global-shortcut` cannot
//! register a system-wide shortcut there. Instead the user binds a command in
//! their desktop's keyboard settings, and that command reaches the running
//! instance either as CLI arguments (via `tauri-plugin-single-instance`) or as
//! a Unix signal. Toggle and commit use the same backend lifecycle as real hotkeys,
//! so there is one downstream path regardless of how dictation was triggered.

use tauri::{AppHandle, Manager};

use crate::bridge::commands;
use crate::session::{recorder::Action, Recorder};
use crate::settings::Settings;

/// Share this PC with the user's other devices, without opening the window.
const SERVE: &str = "--serve";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Toggle,
    Commit,
    Cancel,
}

impl Trigger {
    fn from_arg(arg: &str) -> Option<Self> {
        match arg {
            "--toggle-dictation" => Some(Self::Toggle),
            "--commit-dictation" => Some(Self::Commit),
            "--cancel-dictation" => Some(Self::Cancel),
            _ => None,
        }
    }
}

pub fn trigger(app: &AppHandle, trigger: Trigger, source: &str) {
    log::info!("dictation {trigger:?} requested via {source}");
    let action = match trigger {
        Trigger::Toggle => Action::ToggleDictation,
        Trigger::Commit => Action::Commit,
        Trigger::Cancel => Action::Cancel,
    };
    app.state::<Recorder>().dispatch(app, action);
}

/// Whether this launch asked for [`SERVE`].
pub fn started_to_serve() -> bool {
    std::env::args().any(|arg| arg == SERVE)
}

/// Turn sharing on, as its switch in Settings does.
pub fn serve(app: &AppHandle) {
    if app.state::<Settings>().shares() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = commands::set_sharing(app, true).await {
            log::error!("could not share this PC: {e:?}");
        }
    });
}

/// Handles the arguments a second launch passed to the running instance.
/// Returns `true` when one was a flag, in which case the caller should not
/// also focus the window — the user pressed a shortcut or typed a command,
/// they are working in another application.
pub fn handle_args(app: &AppHandle, args: &[String]) -> bool {
    let mut handled = args.iter().any(|arg| arg == SERVE);
    if handled {
        serve(app);
    }
    for trigger in args.iter().filter_map(|arg| Trigger::from_arg(arg)) {
        self::trigger(app, trigger, "cli");
        handled = true;
    }
    handled
}

/// Deliberately not `SIGUSR1`: `WebKitGTK`, the webview engine on Linux, sends
/// it to its own threads to suspend them for JavaScript garbage collection.
/// Handling it turns every GC cycle into a phantom dictation.
#[cfg(target_os = "linux")]
pub fn listen_for_signals(app: AppHandle) {
    use signal_hook::consts::SIGUSR2;
    use signal_hook::iterator::Signals;

    let mut signals = match Signals::new([SIGUSR2]) {
        Ok(signals) => signals,
        Err(error) => {
            log::warn!("could not register SIGUSR2 handler: {error}");
            return;
        }
    };

    std::thread::spawn(move || {
        for _ in &mut signals {
            trigger(&app, Trigger::Toggle, "SIGUSR2");
        }
    });
}

#[cfg(test)]
#[path = "../../tests/unit/platform/remote.rs"]
mod tests;
