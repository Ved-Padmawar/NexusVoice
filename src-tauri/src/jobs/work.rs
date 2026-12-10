//! What background work needs to run on the one engine it shares: taking
//! turns on it, a cancel switch, giving way to dictation, loading the model,
//! and decoding long audio in chunks. Shared by History's jobs and meeting
//! processing.

use std::ops::Range;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use super::{chunks, RATE};
use crate::engine::{CancelMark, Canceller};
use crate::models::decode::contains_speech;
use crate::models::library::ModelLibrary;
use crate::models::preprocess::normalize_level;
use crate::models::{catalog::ModelEntry, Decoded, Pass, TranscriptionEngine};
use crate::session::recorder::RecordingStatus;
use crate::session::Recorder;

/// How often a job waiting on a recording looks again.
const RECORDING_POLL: Duration = Duration::from_millis(250);

/// A job's cancel switch. Once the job commits, a cancel is refused, so a
/// cancelled job never saves.
#[derive(Default)]
pub struct Stop(AtomicU8);

impl Stop {
    const RUNNING: u8 = 0;
    const CANCELLED: u8 = 1;
    const COMMITTED: u8 = 2;

    /// False when the job already committed.
    pub fn cancel(&self) -> bool {
        self.swap(Self::CANCELLED)
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst) == Self::CANCELLED
    }

    /// False when the job was cancelled first.
    pub fn commit(&self) -> bool {
        self.swap(Self::COMMITTED)
    }

    fn swap(&self, to: u8) -> bool {
        self.0
            .compare_exchange(Self::RUNNING, to, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

pub enum Outcome<D> {
    Done(D),
    Cancelled,
    Failed(String),
}

/// `Ok(None)` is a cancel, the way the engine and the chunk decoding report it.
impl<D> From<Result<Option<D>, String>> for Outcome<D> {
    fn from(result: Result<Option<D>, String>) -> Self {
        match result {
            Ok(Some(done)) => Self::Done(done),
            Ok(None) => Self::Cancelled,
            Err(message) => Self::Failed(message),
        }
    }
}

/// The one speech engine background work shares, so History's jobs and
/// meeting processing never hold two copies of a model. They take turns, one
/// item at a time, first come first served. Dictation keeps an engine of its
/// own.
pub struct Background {
    /// Reaches the engine from before its model loads.
    canceller: Canceller,
    /// Held for the length of one item, so the engine is that item's alone.
    engine: tokio::sync::Mutex<Option<TranscriptionEngine>>,
    /// Workers waiting for their turn.
    waiting: AtomicUsize,
}

impl Background {
    pub fn new() -> Self {
        Self {
            canceller: Canceller::default(),
            engine: tokio::sync::Mutex::new(None),
            waiting: AtomicUsize::new(0),
        }
    }

    /// Run a queue's items until it is empty, each in its own turn on the
    /// engine. The engine is unloaded once no worker is waiting for it.
    pub fn drain<I, D>(
        &self,
        next: impl Fn(&Canceller) -> Option<(I, Arc<Stop>)>,
        run: impl Fn(&I, &Stop, &Canceller, &mut Option<TranscriptionEngine>) -> Outcome<D>,
        finish: impl Fn(I, Outcome<D>),
    ) {
        loop {
            // Waiting happens before the item is taken, so it still shows as
            // queued.
            self.waiting.fetch_add(1, Ordering::SeqCst);
            let mut engine = self.engine.blocking_lock();
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            let Some((item, stop)) = next(&self.canceller) else {
                if self.waiting.load(Ordering::SeqCst) == 0 {
                    *engine = None;
                }
                return;
            };
            // A panic fails this item only; the queue still has to move on, on
            // a fresh engine.
            let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
                run(&item, &stop, &self.canceller, &mut engine)
            }))
            .unwrap_or_else(|_| {
                log::error!("background work panicked");
                *engine = None;
                Outcome::Failed("Processing stopped unexpectedly.".to_string())
            });
            finish(item, outcome);
        }
    }
}

/// One running job's handle on the app: its switch, the canceller of the
/// engine it loads, and how it shows that it waits for a recording.
pub struct Work<'a> {
    pub app: &'a AppHandle,
    pub stop: &'a Stop,
    pub canceller: &'a Canceller,
    /// Told whether the job is waiting for a recording to finish.
    pub paused: &'a dyn Fn(bool),
}

impl Work<'_> {
    /// The engine in `slot`, loaded first when it isn't for `model`: the
    /// background engine, so a job never holds dictation's. `None` when the
    /// job was cancelled.
    pub fn engine<'e>(
        &self,
        slot: &'e mut Option<TranscriptionEngine>,
        model: &'static ModelEntry,
    ) -> Result<Option<&'e TranscriptionEngine>, String> {
        if slot
            .as_ref()
            .is_none_or(|loaded| loaded.entry.id != model.id)
        {
            // The previous model goes before the next one loads.
            *slot = None;
            let app_data_dir = self.app.path().app_data_dir().map_err(|e| e.to_string())?;
            let models_dir = self.app.state::<ModelLibrary>().dir().to_path_buf();
            let loaded = self.yielding(|mark| {
                TranscriptionEngine::new(
                    &models_dir,
                    &app_data_dir,
                    model,
                    self.canceller.clone(),
                    mark,
                )
            });
            *slot = loaded.transpose()?;
        }
        Ok(slot.as_ref())
    }

    /// Decode `samples` chunk by chunk, handing each decode to `each` with
    /// the span of the chunk in the audio, in milliseconds. `progress` hears
    /// how much of the audio is done, 0 to 1. `None` when cancelled.
    pub fn decode_chunks(
        &self,
        engine: &TranscriptionEngine,
        samples: &[f32],
        language: Option<&str>,
        progress: &dyn Fn(f64),
        mut each: impl FnMut(Range<i64>, Decoded),
    ) -> Result<Option<()>, String> {
        let ms = |at: usize| i64::try_from(at * 1000 / RATE as usize).unwrap_or(i64::MAX);
        let mut start = 0;
        for end in chunks::ends(samples) {
            let chunk = &samples[start..end];
            let span = ms(start)..ms(end);
            start = end;
            if contains_speech(chunk, RATE) {
                let pcm = normalize_level(chunk);
                let decoded = self.yielding(|mark| {
                    engine.transcribe_segments(mark, &pcm, "", Pass::Final, language)
                });
                let Some(decoded) = decoded.transpose()? else {
                    return Ok(None);
                };
                // A cut-short chunk would lose words without saying so.
                if decoded.truncated {
                    return Err("Part of the audio couldn't be transcribed.".to_string());
                }
                each(span, decoded);
            } else if self.stop.cancelled() {
                return Ok(None);
            }
            #[allow(clippy::cast_precision_loss)] // sample counts fit f64 exactly
            progress(end as f64 / samples.len() as f64);
        }
        Ok(Some(()))
    }

    /// Run `work` while no recording is: one that starts cuts it, and it runs
    /// again once the recording is done. `None` when the job was cancelled.
    pub fn yielding<T>(
        &self,
        mut work: impl FnMut(CancelMark) -> Result<T, String>,
    ) -> Option<Result<T, String>> {
        loop {
            // Taken before the recording check, so a recording starting after
            // it still cuts the work.
            let mark = self.canceller.mark();
            self.wait_for_recording();
            if self.stop.cancelled() {
                return None;
            }
            let result = work(mark);
            if self.stop.cancelled() {
                return None;
            }
            if result.is_err() && self.canceller.mark() != mark {
                log::info!("a recording cut background work short; running it again");
                continue;
            }
            return Some(result);
        }
    }

    /// Hold here while a recording is in progress or being finished.
    fn wait_for_recording(&self) {
        let busy = || self.app.state::<Recorder>().status() != RecordingStatus::Idle;
        if !busy() {
            return;
        }
        (self.paused)(true);
        while busy() && !self.stop.cancelled() {
            std::thread::sleep(RECORDING_POLL);
        }
        (self.paused)(false);
    }
}
