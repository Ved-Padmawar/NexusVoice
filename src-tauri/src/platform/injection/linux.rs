//! Linux text injection.
//!
//! Wayland grants no protocol for one application to synthesize input into
//! another's window, so the `XTEST` path enigo uses is inert there. Typing goes
//! through xdg-desktop-portal where the compositor supports it, and otherwise
//! through an external helper holding the necessary privilege.
//!
//! Pasting is preferred — one chord instead of a keystroke per character.
//! Where nothing can send the chord, the transcript is typed out instead.

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

use tauri::Manager;

use super::portal;
use super::session::{self, Desktop, Server, Session};
use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Wtype,
    Kwtype,
    Dotool,
    Ydotool,
    Xdotool,
}

impl Tool {
    pub const ALL: [Self; 5] = [
        Self::Wtype,
        Self::Kwtype,
        Self::Dotool,
        Self::Ydotool,
        Self::Xdotool,
    ];

    #[must_use]
    pub fn binary(self) -> &'static str {
        match self {
            Self::Wtype => "wtype",
            Self::Kwtype => "kwtype",
            Self::Dotool => "dotool",
            Self::Ydotool => "ydotool",
            Self::Xdotool => "xdotool",
        }
    }

    /// Ready to paste into a terminal, one per package manager.
    #[must_use]
    pub fn install_commands(self) -> &'static [&'static str] {
        match self {
            Self::Wtype => &[
                "sudo apt install wtype",
                "sudo pacman -S wtype",
                "sudo dnf install wtype",
            ],
            Self::Kwtype => &[],
            Self::Dotool => &["https://sr.ht/~geb/dotool/"],
            Self::Ydotool => &["sudo apt install ydotool", "sudo pacman -S ydotool"],
            Self::Xdotool => &[
                "sudo apt install xdotool",
                "sudo pacman -S xdotool",
                "sudo dnf install xdotool",
            ],
        }
    }

    #[must_use]
    pub fn install_note(self) -> Option<&'static str> {
        match self {
            Self::Wtype | Self::Xdotool => None,
            Self::Kwtype => Some("Available for KDE Plasma from your distribution."),
            Self::Dotool => Some("Needs access to /dev/uinput."),
            Self::Ydotool => Some("Version 1.x also needs ydotoold running."),
        }
    }

    /// Cached per tool, because a paste runs on every dictation and probing
    /// spawns a process. Only positive results are cached, so a tool installed
    /// while the app is running is picked up on the next attempt.
    #[must_use]
    pub fn available(self) -> bool {
        static CACHE: OnceLock<[OnceLock<bool>; Tool::ALL.len()]> = OnceLock::new();
        let slot = &CACHE.get_or_init(Default::default)[self as usize];

        if slot.get() == Some(&true) {
            return true;
        }
        let found = which(self.binary());
        if found {
            let _ = slot.set(true);
        }
        found
    }

    fn type_text(self, text: &str) -> Result<(), String> {
        match self {
            Self::Wtype | Self::Kwtype => self.run(&["--", text]),
            Self::Ydotool => self.run(&["type", "--", text]),
            Self::Xdotool => self.type_via_xdotool(text),
            Self::Dotool => run_dotool(&super::dotool::encode(text)?),
        }
    }

    /// `kwtype` has no key-combination mode, so it is typing-only.
    fn send_paste_chord(self) -> Result<(), String> {
        match self {
            Self::Wtype => self.run(&["-M", "ctrl", "-k", "v", "-m", "ctrl"]),
            Self::Ydotool => self.run(ydotool_syntax()?.paste_chord()),
            Self::Xdotool => {
                let result = self.run(&["key", "--clearmodifiers", "ctrl+v"]);
                release_xdotool_modifiers();
                result
            }
            Self::Dotool => run_dotool("key ctrl+v\n"),
            Self::Kwtype => Err("kwtype cannot send key combinations".to_string()),
        }
    }

    fn command(self) -> Command {
        match self {
            Self::Ydotool => ydotool_command(),
            _ => Command::new(self.binary()),
        }
    }

    fn run(self, args: &[&str]) -> Result<(), String> {
        let output = self
            .command()
            .args(args)
            .output()
            .map_err(|e| format!("failed to run {}: {e}", self.binary()))?;

        check(self.binary(), &output)
    }

    fn type_via_xdotool(self, text: &str) -> Result<(), String> {
        let result = self.run(&["type", "--clearmodifiers", "--", text]);
        release_xdotool_modifiers();
        result
    }
}

/// `dotool` reads its commands from stdin rather than argv.
fn run_dotool(script: &str) -> Result<(), String> {
    let binary = Tool::Dotool.binary();
    let mut child = Command::new(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to run {binary}: {e}"))?;

    child
        .stdin
        .take()
        .ok_or_else(|| format!("{binary} stdin unavailable"))?
        .write_all(script.as_bytes())
        .map_err(|e| format!("failed to write to {binary}: {e}"))?;

    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed to wait for {binary}: {e}"))?;
    check(binary, &output)
}

/// Some tools — ydotool among them — report failures on stdout, so both
/// streams go into the error.
fn check(binary: &str, output: &Output) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    let message = [&output.stderr, &output.stdout]
        .iter()
        .map(|stream| String::from_utf8_lossy(stream).trim().to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Err(format!("{binary} failed: {message}"))
}

/// How the installed `ydotool` spells a key press.
///
/// 1.x takes evdev codes (`29:1 47:1 47:0 29:0`). 0.1.x, which Debian and
/// Ubuntu still ship, takes names (`ctrl+v`) and types codes out as digits
/// while exiting successfully, so a wrong guess pastes "2442" with no error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum YdotoolSyntax {
    Keycodes,
    KeyNames,
}

impl YdotoolSyntax {
    /// Neither release has `--version`; only 0.1.x's help describes a
    /// "key sequence". Anything else is taken to be the current release.
    fn from_key_help(help: &str) -> Self {
        if help.contains("key sequence") {
            Self::KeyNames
        } else {
            Self::Keycodes
        }
    }

    fn paste_chord(self) -> &'static [&'static str] {
        match self {
            // 29 = KEY_LEFTCTRL, 47 = KEY_V.
            Self::Keycodes => &["key", "29:1", "47:1", "47:0", "29:0"],
            Self::KeyNames => &["key", "ctrl+v"],
        }
    }
}

/// Cached once `ydotool` answers.
///
/// # Errors
/// Returns an error when it cannot run. 0.1.x crashes, even when asked for its
/// help, without access to `/dev/uinput`.
fn ydotool_syntax() -> Result<YdotoolSyntax, String> {
    static SYNTAX: OnceLock<YdotoolSyntax> = OnceLock::new();
    if let Some(syntax) = SYNTAX.get() {
        return Ok(*syntax);
    }
    let output = ydotool_command()
        .args(["key", "--help"])
        .output()
        .map_err(|e| format!("failed to run ydotool: {e}"))?;
    // Killed by a signal.
    if output.status.code().is_none() {
        return Err("ydotool crashed; it needs access to /dev/uinput".to_string());
    }
    // 0.1.x prints help on stdout or stderr depending on the build.
    let mut help = String::from_utf8_lossy(&output.stdout).into_owned();
    help.push('\n');
    help.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(*SYNTAX.get_or_init(|| {
        let syntax = YdotoolSyntax::from_key_help(&help);
        log::info!("ydotool key syntax: {syntax:?}");
        syntax
    }))
}

/// Points `ydotool` at the daemon's socket when `YDOTOOL_SOCKET` is unset.
/// 1.x looks only under `$XDG_RUNTIME_DIR`, but distribution services put the
/// socket in `/tmp` (Fedora) or `/run/ydotoold` (NixOS).
fn ydotool_command() -> Command {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    let mut command = Command::new(Tool::Ydotool.binary());
    if std::env::var_os("YDOTOOL_SOCKET").is_some_and(|value| !value.is_empty()) {
        return command;
    }
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    let candidates = [
        format!("{runtime_dir}/.ydotool_socket"),
        "/tmp/.ydotool_socket".to_string(),
        "/run/ydotoold/socket".to_string(),
    ];
    // /tmp is world-writable: trust only a socket owned by root or this user.
    let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).ok();
    if let Some(socket) = candidates.iter().find(|path| {
        std::fs::symlink_metadata(path)
            .is_ok_and(|m| m.file_type().is_socket() && (m.uid() == 0 || Some(m.uid()) == uid))
    }) {
        command.env("YDOTOOL_SOCKET", socket);
    }
    command
}

/// `xdotool --clearmodifiers` restores whatever modifiers were held when it
/// started. If the user releases the hotkey while it types, that restore leaves
/// the modifier latched on the XTEST device for every application. Releasing
/// both sides unconditionally can make a still-held modifier read as up until
/// the next physical event, which is far preferable to a system-wide latch.
/// Lock keys are excluded because key events toggle rather than hold them.
fn release_xdotool_modifiers() {
    let result = Command::new(Tool::Xdotool.binary())
        .arg("keyup")
        .args([
            "Control_L",
            "Control_R",
            "Shift_L",
            "Shift_R",
            "Alt_L",
            "Alt_R",
            "Super_L",
            "Super_R",
        ])
        .output();

    let checked = result
        .map_err(|e| format!("failed to run xdotool: {e}"))
        .and_then(|output| check(Tool::Xdotool.binary(), &output));
    if let Err(error) = checked {
        log::warn!("modifier cleanup: {error}");
    }
}

fn which(binary: &str) -> bool {
    Command::new("which")
        .arg(binary)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Candidates for `session`, best first.
///
/// `wtype` is omitted on GNOME and KDE: neither compositor implements
/// `zwp_virtual_keyboard_manager_v1`, so it exits without typing anything.
/// `ydotool` is last everywhere: it writes through `/dev/uinput`, below the
/// compositor, which makes it the most broadly capable and the most likely to
/// need setup (a running `ydotoold`).
#[must_use]
pub fn candidates(session: Session) -> &'static [Tool] {
    match (session.server, session.desktop) {
        (Server::X11, _) => &[Tool::Xdotool, Tool::Ydotool],
        (Server::Wayland, Desktop::Kde) => &[Tool::Kwtype, Tool::Dotool, Tool::Ydotool],
        (Server::Wayland, Desktop::Gnome) => &[Tool::Dotool, Tool::Ydotool],
        (Server::Wayland, Desktop::Other) => &[Tool::Wtype, Tool::Dotool, Tool::Ydotool],
    }
}

/// Errors when nothing can send the chord, so the caller falls back to typing.
async fn paste_via_clipboard(
    app: &tauri::AppHandle,
    text: &str,
    session: Session,
    candidates: &'static [Tool],
) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;

    app.clipboard()
        .write_text(text.to_string())
        .map_err(|e| format!("clipboard write failed: {e}"))?;

    let settings = app.state::<Settings>();
    if session.server == Server::Wayland && portal::available(&settings).await {
        return portal::send_paste_chord(&settings).await;
    }

    tokio::task::spawn_blocking(move || {
        first_ok(candidates, Tool::send_paste_chord).map_err(|mut failures| {
            failures
                .pop()
                .unwrap_or_else(|| "no tool can send a paste chord".to_string())
        })
    })
    .await
    .map_err(|e| format!("paste task failed: {e}"))?
}

/// Runs `op` on each available tool until one succeeds. The errors are every
/// failure in order, empty when no tool is available.
fn first_ok(tools: &[Tool], op: impl Fn(Tool) -> Result<(), String>) -> Result<(), Vec<String>> {
    let mut failures = Vec::new();
    for tool in tools.iter().copied().filter(|t| t.available()) {
        match op(tool) {
            Ok(()) => return Ok(()),
            Err(error) => failures.push(error),
        }
    }
    Err(failures)
}

/// Whether the next paste waits for the user to answer the desktop's prompt.
pub fn asks_permission(app: &tauri::AppHandle) -> bool {
    session::detect().is_wayland() && portal::asks_permission(&app.state::<Settings>())
}

/// Wayland only; connecting also warms the session so the first dictation does
/// not pay for the permission round-trip.
pub async fn portal_available(app: &tauri::AppHandle) -> bool {
    session::detect().is_wayland() && portal::available(&app.state::<Settings>()).await
}

#[must_use]
pub fn selected() -> Option<Tool> {
    candidates(session::detect())
        .iter()
        .copied()
        .find(|tool| tool.available())
}

/// Tries the portal first on Wayland, then each installed candidate in turn:
/// one that is present but fails (missing daemon, unsupported protocol) falls
/// through to the next rather than ending the attempt.
///
/// Unlike the clipboard platforms this waits until the text is typed, so the
/// caller learns whether injection actually succeeded.
///
/// # Errors
/// Returns the combined failures, or an install hint when the session has no
/// injection tool available at all.
pub async fn type_text(app: &tauri::AppHandle, text: &str) -> Result<(), String> {
    let session = session::detect();
    let candidates = candidates(session);
    let mut failures = Vec::new();

    // One chord beats a keystroke per character.
    match paste_via_clipboard(app, text, session, candidates).await {
        Ok(()) => return Ok(()),
        Err(error) => {
            log::warn!("{error}");
            failures.push(error);
        }
    }

    if session.server == Server::Wayland {
        match portal::type_text(&app.state::<Settings>(), text).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                log::warn!("{error}");
                failures.push(error);
            }
        }
    }

    // Each tool spawns a process and waits, so keep it off the async runtime.
    let owned = text.to_string();
    let typed = tokio::task::spawn_blocking(move || {
        first_ok(candidates, |tool| {
            let result = tool.type_text(&owned);
            match &result {
                Ok(()) => log::debug!("typed transcript with {}", tool.binary()),
                Err(error) => log::warn!("{error}"),
            }
            result
        })
    })
    .await
    .map_err(|e| format!("injection task failed: {e}"))?;

    let Err(spawn_failures) = typed else {
        return Ok(());
    };
    failures.extend(spawn_failures);

    Err(if failures.is_empty() {
        let names: Vec<_> = candidates.iter().map(|t| t.binary()).collect();
        format!(
            "Nothing available to type with on {}. Install one of: {}.",
            session.describe(),
            names.join(", ")
        )
    } else {
        format!(
            "Every text-injection tool failed on {}: {}",
            session.describe(),
            failures.join("; ")
        )
    })
}

#[cfg(test)]
#[path = "../../../tests/unit/platform/injection/linux.rs"]
mod tests;
