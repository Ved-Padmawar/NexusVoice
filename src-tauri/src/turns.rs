//! Whose turn it is on the speech engine. A dictation on this PC goes first,
//! then those of other devices, one at a time, then the transcription jobs.
//! Whoever goes first cuts the work of those behind, who redo it after.

use tokio::sync::{watch, Mutex, MutexGuard};

use crate::engine::Canceller;

#[derive(Clone, Copy, Default)]
struct Now {
    /// A dictation on this PC, until its text is delivered.
    dictating: bool,
    /// Counts them, so work that one interrupted can tell.
    dictations: u64,
    serving: bool,
}

pub struct Turns {
    now: watch::Sender<Now>,
    /// Dictations from other devices, in line.
    devices: Mutex<()>,
    /// Reaches the job at work, its model load included.
    jobs: Canceller,
}

impl Turns {
    pub fn new() -> Self {
        Self {
            now: watch::Sender::new(Now::default()),
            devices: Mutex::default(),
            jobs: Canceller::default(),
        }
    }

    pub fn dictate(&self) -> DictationTurn {
        self.now.send_modify(|now| {
            now.dictating = true;
            now.dictations += 1;
        });
        self.jobs.cancel();
        DictationTurn(self.now.clone())
    }

    /// Wait for the turn of a dictation from another device.
    pub async fn serve(&self) -> DeviceTurn<'_> {
        let in_line = self.devices.lock().await;
        self.now.send_modify(|now| now.serving = true);
        self.jobs.cancel();
        DeviceTurn {
            now: &self.now,
            _in_line: in_line,
        }
    }

    /// What cancels the jobs' work. Mark it before [`Self::until_free`]: a
    /// dictation that starts in between still cuts the work.
    pub const fn jobs(&self) -> &Canceller {
        &self.jobs
    }

    pub fn is_free(&self) -> bool {
        let now = self.now.borrow();
        !now.dictating && !now.serving
    }

    pub async fn until_free(&self) {
        let _ = self
            .now
            .subscribe()
            .wait_for(|now| !now.dictating && !now.serving)
            .await;
    }

    /// Wait out a dictation on this PC, until its text is delivered.
    pub async fn until_delivered(&self) {
        let _ = self.now.subscribe().wait_for(|now| !now.dictating).await;
    }
}

pub struct DictationTurn(watch::Sender<Now>);

impl Drop for DictationTurn {
    fn drop(&mut self) {
        self.0.send_modify(|now| now.dictating = false);
    }
}

pub struct DeviceTurn<'a> {
    now: &'a watch::Sender<Now>,
    _in_line: MutexGuard<'a, ()>,
}

impl DeviceTurn<'_> {
    /// Wait until no dictation on this PC needs the engine.
    pub async fn go(&self) -> Go {
        let mut now = self.now.subscribe();
        let dictations = now
            .wait_for(|now| !now.dictating)
            .await
            .map_or(0, |now| now.dictations);
        Go { now, dictations }
    }
}

impl Drop for DeviceTurn<'_> {
    fn drop(&mut self) {
        self.now.send_modify(|now| now.serving = false);
    }
}

/// The engine is another device's, until a dictation starts on this PC.
#[derive(Clone)]
pub struct Go {
    now: watch::Receiver<Now>,
    dictations: u64,
}

impl Go {
    pub fn interrupted(&self) -> bool {
        self.now.borrow().dictations != self.dictations
    }
}

#[cfg(test)]
#[path = "../tests/unit/turns.rs"]
mod tests;
