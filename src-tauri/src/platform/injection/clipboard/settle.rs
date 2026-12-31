//! When a paste sends its chord and when it hands the clipboard back. Pure, so
//! the timing rules are tested without a clipboard.

use std::time::{Duration, Instant};

/// Shortest wait before the chord. Clipboard watchers read as soon as the
/// clipboard changes; one still reading when the target pastes blocks it.
const WATCHER_HEAD_START: Duration = Duration::from_millis(30);

/// Longest the chord waits for held modifiers, which would turn Ctrl+V into
/// another shortcut, and for other apps to close the clipboard.
const CHORD_PATIENCE: Duration = Duration::from_secs(1);

/// After the target's last read, how long before the clipboard is restored.
/// Some apps read more than once per paste: a probe, then the real read.
const QUIET_PERIOD: Duration = Duration::from_millis(200);

/// The same after a read that may not be the target's. Windows reports only the
/// first, so a slow target may still be about to read.
const UNSURE_QUIET_PERIOD: Duration = Duration::from_millis(750);

/// Settle even without a read. Long enough for a busy target to get there;
/// a paste into a window with no text field never reads at all.
const READ_TIMEOUT: Duration = Duration::from_secs(8);

/// The chord never went out, so no read can follow: settle quickly.
const FAILED_CHORD_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Wait,
    SendChord,
    /// Blocked past `CHORD_PATIENCE`: no chord goes out.
    GiveUp,
    /// Done: hand the clipboard back if it is still ours and the paste landed.
    Settle,
}

/// Whether the target took the paste, as far as reads can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing {
    Landed,
    NotRead,
    /// Another app read the text first; Windows reports only that read.
    Unknown,
}

/// The reads Windows reported for the transcript.
#[derive(Debug, Clone, Copy)]
enum Reads {
    None,
    /// A clipboard watcher reacting to the change, not the paste.
    BeforeChord,
    /// The latest read after the chord.
    After {
        at: Instant,
        by_target: bool,
    },
}

/// One paste, from publishing the transcript to restoring the clipboard.
#[derive(Debug)]
pub struct Timeline {
    published_at: Instant,
    chord_sent_at: Option<Instant>,
    chord_failed: bool,
    reads: Reads,
    ownership_lost: bool,
    /// The target cannot take a paste: no chord, the transcript just stays.
    copy_only: bool,
}

impl Timeline {
    pub const fn new(published_at: Instant) -> Self {
        Self {
            published_at,
            chord_sent_at: None,
            chord_failed: false,
            reads: Reads::None,
            ownership_lost: false,
            copy_only: false,
        }
    }

    /// A paste that is never sent: it settles at once, with nothing read.
    pub const fn copy_only(published_at: Instant) -> Self {
        let mut timeline = Self::new(published_at);
        timeline.copy_only = true;
        timeline
    }

    pub const fn landing(&self) -> Landing {
        if self.chord_failed {
            return Landing::NotRead;
        }
        match self.reads {
            Reads::After { .. } => Landing::Landed,
            Reads::BeforeChord => Landing::Unknown,
            Reads::None => Landing::NotRead,
        }
    }

    pub const fn chord_sent(&mut self, at: Instant, ok: bool) {
        self.chord_sent_at = Some(at);
        self.chord_failed = !ok;
    }

    /// `by_target`: the reader is surely the app being pasted into.
    pub fn record_read(&mut self, at: Instant, by_target: bool) {
        self.reads = if self.chord_sent_at.is_some_and(|sent| at >= sent) {
            Reads::After { at, by_target }
        } else {
            Reads::BeforeChord
        };
    }

    /// Someone else emptied the clipboard: the user copied something, and
    /// their copy wins.
    pub const fn lose_ownership(&mut self) {
        self.ownership_lost = true;
    }

    pub const fn ownership_lost(&self) -> bool {
        self.ownership_lost
    }

    pub const fn awaits_chord(&self) -> bool {
        self.chord_sent_at.is_none()
    }

    /// `blocked`: a chord sent now would not paste.
    pub fn next_step(&self, now: Instant, blocked: bool) -> Step {
        if self.ownership_lost || self.copy_only {
            return Step::Settle;
        }
        let Some(sent) = self.chord_sent_at else {
            let waited = now.duration_since(self.published_at);
            return if !blocked && waited >= WATCHER_HEAD_START {
                Step::SendChord
            } else if blocked && waited >= CHORD_PATIENCE {
                Step::GiveUp
            } else {
                Step::Wait
            };
        };
        let quiet_at = match self.reads {
            Reads::After {
                at,
                by_target: true,
            } => Some(at + QUIET_PERIOD),
            Reads::After { at, .. } => Some(at + UNSURE_QUIET_PERIOD),
            // No later read is reported, so the chord stands in for it.
            Reads::BeforeChord => Some(sent + QUIET_PERIOD),
            Reads::None => None,
        };
        if quiet_at.is_some_and(|quiet| now >= quiet) {
            return Step::Settle;
        }
        let timeout = if self.chord_failed {
            FAILED_CHORD_TIMEOUT
        } else {
            READ_TIMEOUT
        };
        if now.duration_since(sent) >= timeout {
            Step::Settle
        } else {
            Step::Wait
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/platform/injection/clipboard/settle.rs"]
mod tests;
