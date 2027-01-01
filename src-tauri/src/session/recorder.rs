//! The recording lifecycle: arm the microphone, run the decoders while
//! the user speaks, and on stop hand the captured audio to finalize.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::audio::{chime::Chime, error::friendly_capture_error, MicStream, RecordingBuffer};
use crate::mirror::{Patch, Slice, Store};
use crate::models::cache::{EngineCache, EngineLease};
use crate::models::catalog::ModelEntry;
use crate::models::decode::Live;
use crate::models::library::ModelLibrary;
use crate::models::Hints;
use crate::platform::focus::FocusTarget;
use crate::server::{dictation::Answer, Server};
use crate::settings::{MicWhenIdle, Settings};
use crate::sync::lock_recovering;
use crate::text::cleanup::Cleanup;
use crate::text::dictionary::Dictionary;
use crate::turns::{DictationTurn, Turns};

use super::events::{TranscriptionComplete, TranscriptionError, TranscriptionWarning};
use super::finalize::{self, Audio, Recording, Source};
use super::workers::{self, Take};

/// The post-roll alone is 0.2 s, so this only drops a tap.
const MIN_DURATION_SECS: f64 = 0.3;
/// A warm stream delivers on the next callback; a cold open takes longer.
const READY_TIMEOUT: Duration = Duration::from_secs(3);
/// Silence left where a hands-free dictation was paused; long enough for the
/// model to hear a sentence end.
const PAUSE_GAP_MS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Records while the hotkey is held.
    PushToTalk,
    /// Hands-free: toggled on, paused and resumed, then committed.
    Dictation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Recording(Mode),
    /// Dictation only.
    Paused,
    Finalizing(FinishStep),
}

/// What a recording being finished waits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum FinishStep {
    Transcribing,
    Formatting,
    Reconnecting,
    /// The desktop asks the user whether the app may type.
    Permission,
    Pasting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RecordingStatus {
    Idle,
    Recording,
    Dictation,
    DictationPaused,
    Processing,
}

fn status_of(phase: Phase) -> RecordingStatus {
    match phase {
        Phase::Idle => RecordingStatus::Idle,
        Phase::Recording(Mode::PushToTalk) => RecordingStatus::Recording,
        Phase::Recording(Mode::Dictation) => RecordingStatus::Dictation,
        Phase::Paused => RecordingStatus::DictationPaused,
        Phase::Finalizing(_) => RecordingStatus::Processing,
    }
}

/// What a recording captures and decodes with. Each recording keeps the ones
/// it started with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RecordingInput {
    Model,
    Microphone,
    Language,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct RecordingSnapshot {
    pub status: RecordingStatus,
    /// Set while `status` is processing.
    pub step: Option<FinishStep>,
    /// Saved changes the recording in progress does not use.
    pub deferred: Vec<RecordingInput>,
}

impl Slice for RecordingSnapshot {
    fn patch(&self) -> Patch {
        Patch::Recording(self.clone())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Press,
    Release,
    ToggleDictation,
    Pause,
    Resume,
    Commit,
    Cancel,
}

struct Request {
    action: Action,
    at: Instant,
    reply: Option<tokio::sync::oneshot::Sender<Result<(), RecordError>>>,
}

impl Request {
    fn stale(&self, finished_at: Option<Instant>) -> bool {
        finished_at.is_some_and(|finished| self.at <= finished)
    }
}

#[derive(Debug)]
pub enum RecordError {
    AlreadyRunning,
    NotRunning,
    /// Push-to-talk stop while dictation owns the recording.
    DictationRunning,
    NotDictating,
    NotRecording,
    NotPaused,
    Finalizing,
    Capture(String),
    Unavailable(String),
    /// The recorder's own task panicked.
    Failed,
    /// The app is about to restart.
    Restarting,
}

/// Where a recording is decoded, fixed when it starts.
enum Decoder {
    /// This PC, holding on to the model.
    Local {
        lease: EngineLease,
        live: JoinHandle<Live>,
    },
    /// The server, on the model it had then.
    Server {
        model: &'static ModelEntry,
        answer: JoinHandle<Answer>,
    },
}

enum Decoded {
    Local {
        lease: EngineLease,
        live: Live,
    },
    Server {
        model: &'static ModelEntry,
        /// `None` if the decode died.
        answer: Option<Answer>,
    },
}

/// The recording in progress. All it needs goes away with it.
struct Current {
    take: Arc<Take>,
    decoder: Decoder,
    focus: Option<FocusTarget>,
    /// Silence inserted at resumes: in the audio, but not speaking time.
    pause_gap: usize,
}

pub struct Recorder {
    phase: Mutex<Phase>,
    /// Set and read under `phase`, so no recording slips in once a restart holds.
    restarting: AtomicBool,
    /// Set and read under `phase`: a device saved during a recording, which
    /// keeps its stream.
    mic_change_pending: AtomicBool,
    /// What the windows see; written only by `publish`.
    view: Store<RecordingSnapshot>,
    inputs: OnceLock<tokio::sync::mpsc::UnboundedSender<Request>>,
    mic: Arc<MicStream>,
    chime: Chime,
    current: Mutex<Option<Current>>,
    /// The engine, from the start until the text is delivered.
    turn: Mutex<Option<DictationTurn>>,
}

impl Recorder {
    pub fn new() -> Self {
        Self {
            phase: Mutex::new(Phase::Idle),
            restarting: AtomicBool::new(false),
            mic_change_pending: AtomicBool::new(false),
            view: Store::new(RecordingSnapshot {
                status: RecordingStatus::Idle,
                step: None,
                deferred: Vec::new(),
            }),
            inputs: OnceLock::new(),
            mic: Arc::new(MicStream::new()),
            chime: Chime::new(),
            current: Mutex::new(None),
            turn: Mutex::new(None),
        }
    }

    pub fn status(&self) -> RecordingStatus {
        status_of(*lock_recovering(&self.phase))
    }

    /// `engine` owns the model and language a recording keeps.
    fn snapshot(&self, engine: &EngineCache) -> RecordingSnapshot {
        let (phase, mic) = {
            let phase = lock_recovering(&self.phase);
            (*phase, self.mic_change_pending.load(Ordering::SeqCst))
        };
        let kept = engine.deferred();
        let deferred = [
            (kept.model, RecordingInput::Model),
            (mic, RecordingInput::Microphone),
            (kept.language, RecordingInput::Language),
        ]
        .into_iter()
        .filter_map(|(deferred, input)| deferred.then_some(input))
        .collect();
        RecordingSnapshot {
            status: status_of(phase),
            step: match phase {
                Phase::Finalizing(step) => Some(step),
                _ => None,
            },
            deferred,
        }
    }

    /// Tell the windows what finishing waits on now.
    pub fn waits_on(&self, app: &AppHandle, now: FinishStep) {
        if let Phase::Finalizing(step) = &mut *lock_recovering(&self.phase) {
            *step = now;
        }
        self.publish(app);
    }

    /// Send the windows the recording as it is now. Read under the view's
    /// lock, so a publish that ran late can never send an older state.
    fn publish(&self, app: &AppHandle) {
        let engine = app.state::<EngineCache>();
        self.view.set(|view| *view = self.snapshot(&engine));
    }

    /// Republish whenever the engine's deferred changes do.
    pub fn follow_engine(app: &AppHandle) {
        let mut changes = app.state::<EngineCache>().watch_deferred();
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            while changes.changed().await.is_ok() {
                app.state::<Self>().publish(&app);
            }
        });
    }

    // Enqueue synchronously in OS callback order. The receiver survives every
    // renderer reload, including a release while microphone startup awaits.
    fn sender(&self, app: &AppHandle) -> &tokio::sync::mpsc::UnboundedSender<Request> {
        self.inputs.get_or_init(|| {
            let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<Request>();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let mut finished_at = None;
                while let Some(request) = receiver.recv().await {
                    let recorder = app.state::<Self>();
                    let before = recorder.status();
                    let result = if request.stale(finished_at) {
                        Err(RecordError::Finalizing)
                    } else {
                        recorder.apply_supervised(&app, request.action).await
                    };
                    if result.is_ok()
                        && before != RecordingStatus::Idle
                        && recorder.status() == RecordingStatus::Idle
                    {
                        // Inputs queued behind finalization must not start a
                        // delayed recording after the user already released.
                        finished_at = Some(Instant::now());
                    }
                    recorder.publish(&app);
                    if let Some(reply) = request.reply {
                        let _ = reply.send(result);
                    } else if let Err(RecordError::Unavailable(message)) = result {
                        let _ = TranscriptionWarning(message).emit(&app);
                    }
                }
            });
            sender
        })
    }

    pub fn dispatch(&self, app: &AppHandle, action: Action) {
        if self.status() != RecordingStatus::Processing {
            let _ = self.sender(app).send(Request {
                action,
                at: Instant::now(),
                reply: None,
            });
        }
    }

    pub async fn request(&self, app: &AppHandle, action: Action) -> Result<(), RecordError> {
        if self.status() == RecordingStatus::Processing {
            return Err(RecordError::Finalizing);
        }
        let (reply, response) = tokio::sync::oneshot::channel();
        self.sender(app)
            .send(Request {
                action,
                at: Instant::now(),
                reply: Some(reply),
            })
            .map_err(|_| RecordError::NotRunning)?;
        response.await.map_err(|_| RecordError::NotRunning)?
    }

    /// Runs `apply` as its own task, so a panic cannot end the request loop.
    async fn apply_supervised(&self, app: &AppHandle, action: Action) -> Result<(), RecordError> {
        let task_app = app.clone();
        let task = tauri::async_runtime::spawn(async move {
            task_app.state::<Self>().apply(&task_app, action).await
        });
        match task.await {
            Ok(outcome) => outcome,
            Err(e) => {
                log::error!("recorder task failed: {e}");
                self.abandon(&app.state::<EngineCache>()).await;
                let _ = TranscriptionError(
                    "Recording failed unexpectedly. Please try again.".to_string(),
                )
                .emit(app);
                Err(RecordError::Failed)
            }
        }
    }

    async fn apply(&self, app: &AppHandle, action: Action) -> Result<(), RecordError> {
        match action {
            Action::Press => self.start(app, Mode::PushToTalk).await,
            Action::Release => self.stop(app).await,
            Action::ToggleDictation => {
                let phase = *lock_recovering(&self.phase);
                match phase {
                    Phase::Idle => self.start(app, Mode::Dictation).await,
                    Phase::Recording(Mode::Dictation) => self.pause(),
                    Phase::Paused => self.resume(),
                    _ => Err(RecordError::NotDictating),
                }
            }
            Action::Pause => self.pause(),
            Action::Resume => self.resume(),
            Action::Commit => self.commit(app).await,
            Action::Cancel => {
                self.cancel(&app.state::<EngineCache>()).await;
                Ok(())
            }
        }
    }

    /// Refuse new recordings until `release_restart`. False while a dictation is
    /// still being recorded or transcribed.
    pub fn hold_for_restart(&self) -> bool {
        let phase = lock_recovering(&self.phase);
        let idle = *phase == Phase::Idle;
        if idle {
            self.restarting.store(true, Ordering::SeqCst);
        }
        idle
    }

    pub fn release_restart(&self) {
        let _phase = lock_recovering(&self.phase);
        self.restarting.store(false, Ordering::SeqCst);
    }

    fn claim_start(&self, mode: Mode) -> Result<(), RecordError> {
        let mut phase = lock_recovering(&self.phase);
        if *phase != Phase::Idle {
            return Err(RecordError::AlreadyRunning);
        }
        if self.restarting.load(Ordering::SeqCst) {
            return Err(RecordError::Restarting);
        }
        *phase = Phase::Recording(mode);
        Ok(())
    }

    /// Start recording. Reports success only once the mic delivers audio; a
    /// failed open, a dead stream or a silent device aborts the recording.
    async fn start(&self, app: &AppHandle, mode: Mode) -> Result<(), RecordError> {
        if self.status() != RecordingStatus::Idle {
            return Err(RecordError::AlreadyRunning);
        }
        let focus = crate::platform::focus::foreground_app();
        let on_server = app.state::<Settings>().uses_server();
        if on_server {
            app.state::<Server>()
                .ready()
                .map_err(RecordError::Unavailable)?;
        } else if !model_available(app).await {
            return Err(RecordError::Unavailable(
                "No model installed - download one in Settings".to_string(),
            ));
        }
        self.claim_start(mode)?;
        *lock_recovering(&self.turn) = Some(app.state::<Turns>().dictate());
        self.publish(app);
        self.prepare(app, focus, on_server);

        let ready = self.mic.ready_signal();
        let timed_out = tauri::async_runtime::spawn_blocking(move || {
            let (lock, cvar) = &*ready;
            let (_guard, wait) = cvar
                .wait_timeout_while(lock_recovering(lock), READY_TIMEOUT, |ready| !*ready)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            wait.timed_out()
        })
        .await
        .unwrap_or(false);

        let Some(e) = self
            .mic
            .take_error()
            .or_else(|| timed_out.then(|| "microphone is not responding".to_string()))
        else {
            // The mic is delivering now, so the chime means "listening".
            if app.state::<Settings>().pill().start_sound {
                self.chime.play();
            }
            return Ok(());
        };
        self.abandon(&app.state::<EngineCache>()).await;
        let _ = TranscriptionError(friendly_capture_error(&e)).emit(app);
        Err(RecordError::Capture(e))
    }

    /// Arm the mic and start the workers. The mic is held open across
    /// recordings, so arming is an atomic store, not a device open.
    fn prepare(&self, app: &AppHandle, focus: Option<FocusTarget>, on_server: bool) {
        let settings = app.state::<Settings>();
        let lease = (!on_server).then(|| app.state::<EngineCache>().lease(&settings));
        let language = lease.as_ref().map_or_else(
            || settings.language(),
            |lease| lease.language().map(str::to_string),
        );
        let hints = Hints {
            language,
            vocabulary: app.state::<Dictionary>().vocabulary(),
        };
        Cleanup::warm(app);

        // Arm first: it clears the previous error, which the open below may set.
        self.mic.arm();
        if settings.pill().start_sound {
            self.chime.warm();
        }
        self.mic.warm_up(settings.input_device());

        let take = Arc::new(Take::new(Arc::clone(&self.mic), hints));
        workers::spawn_waveform(app, &take);
        let decoder = if let Some(lease) = lease {
            load_engine(app);
            Decoder::Local {
                lease,
                live: workers::spawn_here(app, &take),
            }
        } else {
            Decoder::Server {
                model: settings.active_model(),
                answer: workers::spawn_on_server(app, &take),
            }
        };
        *lock_recovering(&self.current) = Some(Current {
            take,
            decoder,
            focus,
            pause_gap: 0,
        });
    }

    fn pause(&self) -> Result<(), RecordError> {
        self.transition(
            Phase::Recording(Mode::Dictation),
            Phase::Paused,
            RecordError::NotRecording,
        )?;
        self.mic.pause();
        self.chime.cancel();
        Ok(())
    }

    fn resume(&self) -> Result<(), RecordError> {
        self.transition(
            Phase::Paused,
            Phase::Recording(Mode::Dictation),
            RecordError::NotPaused,
        )?;
        self.mark_pause_in_audio();
        self.mic.resume();
        Ok(())
    }

    /// Paused audio is dropped, so the speech either side of a pause would run
    /// together and the model would write them as one sentence. A stretch of
    /// silence keeps the pause audible to it.
    fn mark_pause_in_audio(&self) {
        let gap = self.mic.sample_rate() as usize * PAUSE_GAP_MS / 1000;
        let marked = self.mic.read(|audio| {
            let marked = !audio.is_empty();
            if marked {
                audio.extend(std::iter::repeat_n(0.0, gap));
            }
            marked
        });
        if let Some(current) = lock_recovering(&self.current).as_mut().filter(|_| marked) {
            current.pause_gap += gap;
        }
    }

    fn transition(
        &self,
        from: Phase,
        to: Phase,
        wrong_phase: RecordError,
    ) -> Result<(), RecordError> {
        let mut phase = lock_recovering(&self.phase);
        if *phase == from {
            *phase = to;
            return Ok(());
        }
        Err(match *phase {
            Phase::Recording(Mode::Dictation) | Phase::Paused => wrong_phase,
            _ => RecordError::NotDictating,
        })
    }

    fn claim_finish(&self, mode: Mode) -> Result<(), RecordError> {
        let mut phase = lock_recovering(&self.phase);
        match (mode, *phase) {
            (Mode::PushToTalk, Phase::Recording(Mode::PushToTalk))
            | (Mode::Dictation, Phase::Recording(Mode::Dictation) | Phase::Paused) => {}
            (_, Phase::Finalizing(_)) => return Err(RecordError::Finalizing),
            (Mode::PushToTalk, Phase::Recording(Mode::Dictation) | Phase::Paused) => {
                return Err(RecordError::DictationRunning)
            }
            (Mode::PushToTalk, Phase::Idle) => return Err(RecordError::NotRunning),
            (Mode::Dictation, _) => return Err(RecordError::NotDictating),
        }
        *phase = Phase::Finalizing(FinishStep::Transcribing);
        Ok(())
    }

    async fn stop(&self, app: &AppHandle) -> Result<(), RecordError> {
        self.claim_finish(Mode::PushToTalk)?;
        self.publish(app);
        self.finish(app).await;
        Ok(())
    }

    async fn commit(&self, app: &AppHandle) -> Result<(), RecordError> {
        self.claim_finish(Mode::Dictation)?;
        self.mic.resume();
        self.publish(app);
        self.finish(app).await;
        Ok(())
    }

    /// Discard the recording without transcribing it.
    async fn cancel(&self, engine: &EngineCache) {
        {
            let mut phase = lock_recovering(&self.phase);
            if !matches!(*phase, Phase::Recording(_) | Phase::Paused) {
                return;
            }
            *phase = Phase::Finalizing(FinishStep::Transcribing);
        }
        self.abandon(engine).await;
    }

    async fn abandon(&self, engine: &EngineCache) {
        let current = lock_recovering(&self.current).take();
        if let Some(current) = &current {
            current.take.discard();
        }
        self.chime.cancel();
        self.mic.disarm();
        // Stops the decode in flight, so the wait below is short.
        if let Some(engine) = engine.loaded() {
            engine.cancel();
        }
        // The next recording clears the audio this worker still reads.
        match current.map(|current| current.decoder) {
            Some(Decoder::Local { live, .. }) => drop(live.await),
            Some(Decoder::Server { answer, .. }) => drop(answer.await),
            None => {}
        }
        self.reset();
    }

    pub fn set_mic_when_idle(&self, choice: MicWhenIdle) {
        self.mic.set_when_idle(choice);
        self.chime.set_keep_open(choice == MicWhenIdle::KeepOpen);
    }

    /// Set the microphone up before the first recording, unless it is to stay
    /// closed between recordings.
    pub fn ready_mic(&self, settings: &Settings) {
        if settings.mic_when_idle() != MicWhenIdle::Close {
            self.mic.prepare(settings.input_device());
        }
    }

    /// The saved device changed: the next recording opens it.
    pub fn change_mic(&self, app: &AppHandle) {
        if self.release_mic_or_defer() {
            self.publish(app);
        }
    }

    /// Idle, release the device now; otherwise the recording keeps its stream
    /// and the change waits. True when it newly started waiting. Holds the
    /// phase across the close, so a start can't slip in and lose its stream.
    fn release_mic_or_defer(&self) -> bool {
        let phase = lock_recovering(&self.phase);
        if *phase == Phase::Idle {
            self.mic.close();
            return false;
        }
        !self.mic_change_pending.swap(true, Ordering::SeqCst)
    }

    /// The app is exiting: stop everything and release the device.
    pub fn shutdown(&self) {
        if let Some(current) = lock_recovering(&self.current).take() {
            current.take.stop();
        }
        self.reset();
        self.mic.shutdown();
    }

    fn reset(&self) {
        {
            let mut phase = lock_recovering(&self.phase);
            // The next recording opens the saved device anyway.
            self.mic_change_pending.store(false, Ordering::SeqCst);
            *phase = Phase::Idle;
        }
        lock_recovering(&self.turn).take();
    }

    /// Stop capturing and hand the audio to finalize. Every outcome reaches
    /// the user as an event, so this never fails the caller.
    async fn finish(&self, app: &AppHandle) {
        // Before capture stops: a long recording would otherwise look idle and
        // the watcher could unload the engine this stop is about to use.
        app.state::<EngineCache>().touch();
        let Some(current) = lock_recovering(&self.current).take() else {
            self.reset();
            return;
        };
        current.take.stop();
        self.chime.cancel();

        let mic = Arc::clone(&self.mic);
        tauri::async_runtime::spawn_blocking(move || mic.disarm_after_post_roll())
            .await
            .ok();
        // Finalize decodes this audio again anyway. Not stopped before the
        // post-roll: a pass that ends within it costs nothing and settles words.
        if let Some(engine) = app.state::<EngineCache>().loaded() {
            engine.interrupt();
        }
        // The engine's deadlines, and the server connection's, bound the wait.
        // A decode that died leaves finalize the whole recording.
        let decoded = match current.decoder {
            Decoder::Local { lease, live } => Decoded::Local {
                lease,
                live: live.await.unwrap_or_default(),
            },
            Decoder::Server { model, answer } => Decoded::Server {
                model,
                answer: answer.await.ok(),
            },
        };

        let samples = self.mic.read(RecordingBuffer::take);
        let sample_rate = self.mic.sample_rate();
        let duration_seconds = speaking_seconds(samples.len(), current.pause_gap, sample_rate);

        // Set when the mic died mid-recording; what it captured first still counts.
        let mic_error = self.mic.take_error();
        if duration_seconds.is_none_or(|secs| secs < MIN_DURATION_SECS) {
            drop(decoded);
            self.reset();
            let _ = match mic_error {
                Some(e) => TranscriptionError(friendly_capture_error(&e)).emit(app),
                None => TranscriptionComplete {
                    paste_error: None,
                    saved: false,
                }
                .emit(app),
            };
            return;
        }
        if let Some(e) = mic_error {
            log::warn!("microphone failed mid-recording, finalizing what was captured: {e}");
            let _ = TranscriptionWarning(
                "Your microphone stopped mid-recording, so the transcript may be cut off."
                    .to_string(),
            )
            .emit(app);
        }

        let focus = current.focus;
        let audio = Audio {
            samples,
            sample_rate,
            duration_seconds,
        };
        let source = match decoded {
            Decoded::Server { model, answer } => Source::Server { answer, model },
            Decoded::Local { lease, live } => {
                let settings = app.state::<Settings>();
                match app.state::<EngineCache>().get_or_load(&settings).await {
                    Ok(engine) => Source::Local {
                        engine,
                        lease,
                        live,
                    },
                    Err(e) => {
                        log::error!("engine load failed: {e}");
                        finalize::keep_untranscribed(app, audio, focus).await;
                        drop(lease);
                        self.reset();
                        let _ = TranscriptionError(e).emit(app);
                        return;
                    }
                }
            }
        };
        finalize::run(
            app,
            Recording {
                source,
                hints: current.take.hints.clone(),
                audio,
                focus,
            },
        )
        .await;
        self.reset();
    }
}

/// How long the user spoke, in `recorded` samples of which `pause_gap` stand for
/// pauses.
fn speaking_seconds(recorded: usize, pause_gap: usize, sample_rate: u32) -> Option<f64> {
    let spoken = recorded.saturating_sub(pause_gap);
    #[allow(clippy::cast_precision_loss)]
    (sample_rate > 0 && spoken > 0).then(|| spoken as f64 / f64::from(sample_rate))
}

/// Whether this PC has a model to load, or one loaded already.
async fn model_available(app: &AppHandle) -> bool {
    app.state::<EngineCache>().loaded().is_some() || ModelLibrary::find_usable(app).await.is_some()
}

/// Startup warmup is fire-and-forget, so the engine can still be missing when
/// the hotkey lands. Spawned, not awaited, so the load races the recording
/// instead of delaying capture.
fn load_engine(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = app
            .state::<EngineCache>()
            .get_or_load(&app.state::<Settings>())
            .await
        {
            log::debug!("engine not available while recording: {e}");
        }
    });
}

#[cfg(test)]
#[path = "../../tests/unit/session/recorder.rs"]
mod tests;
