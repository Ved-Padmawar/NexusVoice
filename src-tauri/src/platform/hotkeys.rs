//! Global shortcuts: bound with the OS while the app runs, saved in settings.

use std::cell::OnceCell;
use std::time::Duration;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde::Deserialize;
use specta::Type;
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

use crate::mirror::{Committed, Patch, Slice, Store};
use crate::session::{recorder::Action, Recorder};
use crate::settings::{HotkeyBindings, Settings};
use crate::sync::lock_recovering;

/// How long the key editor may hold the shortcuts released before they return.
const CAPTURE_LEASE: Duration = Duration::from_secs(60);

thread_local! {
    /// The OS requires the main thread for it, so only `on_main_thread` uses it.
    static MANAGER: OnceCell<GlobalHotKeyManager> = const { OnceCell::new() };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HotkeyKind {
    /// Records while held.
    PushToTalk,
    /// Starts, pauses and resumes hands-free dictation.
    Dictation,
    /// Finishes hands-free dictation.
    DictationCommit,
}

impl HotkeyKind {
    const ALL: [Self; 3] = [Self::PushToTalk, Self::Dictation, Self::DictationCommit];

    fn of(self, bindings: &HotkeyBindings) -> Option<&str> {
        match self {
            Self::PushToTalk => bindings.push_to_talk.as_deref(),
            Self::Dictation => bindings.dictation.as_deref(),
            Self::DictationCommit => bindings.dictation_commit.as_deref(),
        }
    }

    /// What the role is called in the settings, for messages.
    pub const fn label(self) -> &'static str {
        match self {
            Self::PushToTalk => "Recording",
            Self::Dictation => "Dictation",
            Self::DictationCommit => "Finish dictation",
        }
    }

    fn slot(self, bindings: &mut HotkeyBindings) -> &mut Option<String> {
        match self {
            Self::PushToTalk => &mut bindings.push_to_talk,
            Self::Dictation => &mut bindings.dictation,
            Self::DictationCommit => &mut bindings.dictation_commit,
        }
    }
}

#[derive(Debug)]
pub enum HotkeyError {
    /// Another role already uses this combination.
    Conflict {
        hotkey: String,
        with: HotkeyKind,
    },
    /// Another application holds the combination.
    InUse,
    PermissionDenied,
    Register(String),
    Unregister(String),
    Save(String),
}

/// The role other than `kind` that is already bound to `hotkey`. Case is
/// ignored: the recorder's casing varies with how the key was pressed.
pub fn conflicting_role(
    bindings: &HotkeyBindings,
    kind: HotkeyKind,
    hotkey: &str,
) -> Option<HotkeyKind> {
    HotkeyKind::ALL.into_iter().find(|&other| {
        other != kind
            && other
                .of(bindings)
                .is_some_and(|bound| bound.eq_ignore_ascii_case(hotkey))
    })
}

/// The shortcuts bound with the OS right now. A saved shortcut another
/// application holds at startup stays saved but is missing here.
#[derive(Clone, PartialEq)]
struct Bound(HotkeyBindings);

impl Slice for Bound {
    fn patch(&self) -> Patch {
        Patch::Hotkeys(self.0.clone())
    }
}

pub struct Hotkeys {
    /// Spans each change of what is bound, its save included (this is the
    /// saved set's only writer), so concurrent changes can't overwrite each
    /// other.
    changing: Mutex<()>,
    bound: Store<Bound>,
    /// What the OS holds for us, and the role each one plays.
    registered: std::sync::Mutex<Vec<(HotKey, HotkeyKind)>>,
    /// Ends the current capture lease on its own if it is never released.
    lease_expiry: std::sync::Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl Hotkeys {
    pub fn new() -> Self {
        Self {
            changing: Mutex::new(()),
            bound: Store::new(Bound(HotkeyBindings::default())),
            registered: std::sync::Mutex::default(),
            lease_expiry: std::sync::Mutex::new(None),
        }
    }

    /// Send presses and releases to the recorder. Called once, at startup.
    pub fn listen(app: &AppHandle) {
        let app = app.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            let role = lock_recovering(&app.state::<Self>().registered)
                .iter()
                .find(|(hotkey, _)| hotkey.id() == event.id)
                .map(|&(_, kind)| kind);
            if let Some(action) = role.and_then(|kind| action_for(kind, event.state)) {
                app.state::<Recorder>().dispatch(&app, action);
            }
        }));
    }

    /// Bind the saved shortcuts at startup, each on its own.
    pub async fn restore(&self, app: &AppHandle, settings: &Settings) {
        let _changing = self.changing.lock().await;
        if let Err(e) = self.unbind_all(app) {
            log::error!("failed to clear hotkeys: {e:?}");
            return;
        }
        let bound = bind_available(&settings.hotkeys(), |kind, hotkey| {
            self.bind(app, hotkey, kind)
        });
        self.bound.set(|b| b.0 = bound);
    }

    /// Bind `hotkey` to `kind`, or unbind it with `None`. A rejected change
    /// rebinds the previous set, so a failure never drops working hotkeys.
    pub async fn set(
        &self,
        app: &AppHandle,
        settings: &Settings,
        kind: HotkeyKind,
        hotkey: Option<String>,
    ) -> Result<Committed, HotkeyError> {
        let _changing = self.changing.lock().await;
        let bound = self.bound.read(|b| b.0.clone());
        let mut saved = settings.hotkeys();
        if let Some((hotkey, with)) = hotkey
            .as_deref()
            .and_then(|h| Some((h, conflicting_role(&saved, kind, h)?)))
        {
            return Err(HotkeyError::Conflict {
                hotkey: hotkey.to_owned(),
                with,
            });
        }

        let mut next = bound.clone();
        kind.slot(&mut next).clone_from(&hotkey);
        if let Err(e) = self.bind_all(app, &next) {
            let _ = self.bind_all(app, &bound);
            return Err(e);
        }
        *kind.slot(&mut saved) = hotkey;
        // A shortcut that wasn't saved must not stay live for the session.
        let committed = settings.set_hotkeys(saved).map_err(|e| {
            let _ = self.bind_all(app, &bound);
            HotkeyError::Save(e.to_string())
        })?;
        self.bound.set(|b| b.0 = next);
        self.end_lease();
        Ok(committed)
    }

    /// Release every shortcut with the OS until `resume`, a `set`, or the lease expires.
    pub async fn suspend(&self, app: &AppHandle) -> Result<(), HotkeyError> {
        let _changing = self.changing.lock().await;
        self.unbind_all(app)?;

        let handle = app.clone();
        let expiry = tauri::async_runtime::spawn(async move {
            tokio::time::sleep(CAPTURE_LEASE).await;
            handle
                .state::<Self>()
                .restore(&handle, &handle.state::<Settings>())
                .await;
        });
        if let Some(previous) = lock_recovering(&self.lease_expiry).replace(expiry) {
            previous.abort();
        }
        Ok(())
    }

    /// End the capture lease and bind the saved shortcuts again, each on its own.
    pub async fn resume(&self, app: &AppHandle, settings: &Settings) {
        self.end_lease();
        self.restore(app, settings).await;
    }

    fn end_lease(&self) {
        if let Some(expiry) = lock_recovering(&self.lease_expiry).take() {
            expiry.abort();
        }
    }

    /// Clear all shortcuts, then bind each requested one. If any fails, none
    /// stays bound, so a partial set is never left live.
    fn bind_all(&self, app: &AppHandle, bindings: &HotkeyBindings) -> Result<(), HotkeyError> {
        self.unbind_all(app)?;
        for kind in HotkeyKind::ALL {
            let Some(hotkey) = kind.of(bindings) else {
                continue;
            };
            if let Err(e) = self.bind(app, hotkey, kind) {
                let _ = self.unbind_all(app);
                return Err(e);
            }
        }
        Ok(())
    }

    fn bind(&self, app: &AppHandle, hotkey: &str, kind: HotkeyKind) -> Result<(), HotkeyError> {
        let hotkey: HotKey = hotkey
            .parse()
            .map_err(|e| HotkeyError::Register(format!("{e}")))?;
        on_main_thread(app, move |manager| manager.register(hotkey)).map_err(register_error)?;
        lock_recovering(&self.registered).push((hotkey, kind));
        Ok(())
    }

    fn unbind_all(&self, app: &AppHandle) -> Result<(), HotkeyError> {
        let hotkeys: Vec<HotKey> = lock_recovering(&self.registered)
            .drain(..)
            .map(|(hotkey, _)| hotkey)
            .collect();
        on_main_thread(app, move |manager| manager.unregister_all(&hotkeys))
            .map_err(|e| HotkeyError::Unregister(e.to_string()))
    }
}

/// Bind each saved shortcut on its own and return the ones that took; a
/// failure is logged, so one conflict never disables the rest.
fn bind_available(
    saved: &HotkeyBindings,
    mut bind: impl FnMut(HotkeyKind, &str) -> Result<(), HotkeyError>,
) -> HotkeyBindings {
    let mut bound = HotkeyBindings::default();
    for kind in HotkeyKind::ALL {
        let Some(hotkey) = kind.of(saved) else {
            continue;
        };
        match bind(kind, hotkey) {
            Ok(()) => *kind.slot(&mut bound) = Some(hotkey.to_owned()),
            Err(e) => log::error!("could not restore the {kind:?} hotkey: {e:?}"),
        }
    }
    bound
}

/// Push-to-talk acts on press and release; the dictation keys only on press.
const fn action_for(kind: HotkeyKind, state: HotKeyState) -> Option<Action> {
    match (kind, state) {
        (HotkeyKind::PushToTalk, HotKeyState::Pressed) => Some(Action::Press),
        (HotkeyKind::PushToTalk, HotKeyState::Released) => Some(Action::Release),
        (HotkeyKind::Dictation, HotKeyState::Pressed) => Some(Action::ToggleDictation),
        (HotkeyKind::DictationCommit, HotKeyState::Pressed) => Some(Action::Commit),
        (HotkeyKind::Dictation | HotkeyKind::DictationCommit, HotKeyState::Released) => None,
    }
}

/// Run `task` with the manager on the main thread and wait for its result.
fn on_main_thread(
    app: &AppHandle,
    task: impl FnOnce(&GlobalHotKeyManager) -> global_hotkey::Result<()> + Send + 'static,
) -> global_hotkey::Result<()> {
    let (done, result) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = done.send(with_manager(task));
    })
    .map_err(std::io::Error::other)?;
    result.recv().map_err(std::io::Error::other)?
}

fn with_manager(
    task: impl FnOnce(&GlobalHotKeyManager) -> global_hotkey::Result<()>,
) -> global_hotkey::Result<()> {
    MANAGER.with(|cell| {
        if let Some(manager) = cell.get() {
            return task(manager);
        }
        let manager = GlobalHotKeyManager::new()?;
        task(cell.get_or_init(|| manager))
    })
}

fn register_error(error: global_hotkey::Error) -> HotkeyError {
    match error {
        global_hotkey::Error::AlreadyRegistered(_) => HotkeyError::InUse,
        global_hotkey::Error::OsError(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            HotkeyError::PermissionDenied
        }
        e => HotkeyError::Register(e.to_string()),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/platform/hotkeys.rs"]
mod tests;
