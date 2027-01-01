//! Parent side: [`Supervisor`], the owner of one model's worker process.
//! Dropping it ends the worker, freeing the model's CPU and GPU memory.
//!
//! Calls take turns on the owner lock. Each call to the worker has a deadline
//! scaled to its audio; a worker that misses it is killed as hung. A crashed or
//! hung transcription is retried once in a fresh worker, on the CPU if the GPU
//! failed. [`Supervisor::cancel`] bypasses the lock and kills the busy worker;
//! [`Supervisor::interrupt`] bypasses it too, but only stops a provisional run.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use log::{debug, error, info, warn};
use serde::Serialize;
use specta::Type;
use transcribe_cpp::{Backend, RunOptions, StreamOptions, StreamText, StreamUpdate, Transcript};

use super::process::{encode_request, Control, Failure, Worker};
use super::protocol::{LoadedInfo, Request, Response};
use crate::sync::lock_recovering;

/// Spawn and backend init, which on a first GPU use may compile shaders.
const HELLO_TIMEOUT: Duration = Duration::from_secs(60);
/// Model loads stay generous: a slow load is slow, not hung.
const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// Floor for stream calls that do no decoding (begin, reset).
const CALL_FLOOR: Duration = Duration::from_secs(30);
const SAMPLE_RATE: f64 = 16_000.0;

/// Set once a GPU worker crashes or hangs: later workers this run are CPU-only.
static GPU_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// How long decoding may take before a worker counts as hung. A GPU hang is
/// retried on CPU, so it is caught soon; a CPU hang is not, so its deadline
/// leaves room for a slow machine.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Deadlines {
    /// Floor for a stream feed or finalize (short chunks, shader compiles).
    call_floor: Duration,
    /// Floor for a batch run: Whisper encodes a full 30 s window however
    /// short the clip.
    run_floor: Duration,
    /// Work on N seconds of audio may take up to this many times N.
    audio_factor: f64,
}

const GPU_DEADLINES: Deadlines = Deadlines {
    call_floor: Duration::from_secs(30),
    run_floor: Duration::from_secs(60),
    audio_factor: 10.0,
};

/// A large model on an older CPU runs slower than real time.
const CPU_DEADLINES: Deadlines = Deadlines {
    call_floor: Duration::from_secs(120),
    run_floor: Duration::from_secs(300),
    audio_factor: 20.0,
};

impl Deadlines {
    fn for_device(on_gpu: bool) -> Self {
        if on_gpu {
            GPU_DEADLINES
        } else {
            CPU_DEADLINES
        }
    }

    /// Deadline for stream work on `samples` of 16 kHz audio.
    #[allow(clippy::cast_precision_loss)] // audio-sized counts fit f64 exactly enough
    fn audio(&self, samples: usize) -> Duration {
        self.call_floor.max(Duration::from_secs_f64(
            samples as f64 / SAMPLE_RATE * self.audio_factor,
        ))
    }

    /// Deadline for a batch run on `samples` of 16 kHz audio.
    fn run(&self, samples: usize) -> Duration {
        self.run_floor.max(self.audio(samples))
    }
}

#[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)] // clamped non-negative
fn ms_to_samples(ms: i64) -> usize {
    (ms.max(0) as usize) * (SAMPLE_RATE as usize / 1000)
}

/// How to start a worker, kept so a dead one can be replaced.
#[derive(Debug, Clone)]
pub struct WorkerSpec {
    /// The executable to relaunch as a worker; see [`super::worker_exe`].
    pub exe: PathBuf,
    pub model: PathBuf,
    /// Where the CUDA pack lives.
    pub app_data_dir: PathBuf,
}

#[derive(Debug)]
pub enum EngineError {
    /// [`Supervisor::cancel`] stopped the work.
    Cancelled,
    /// A transcribe.cpp error, or a worker failure that could not be recovered.
    Failed(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("transcription was cancelled"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

/// Whether an engine can decode now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EngineState {
    /// Nothing is loaded; the next recording loads it.
    #[default]
    Off,
    Loading,
    /// Replacing a worker that crashed or hung.
    Restarting,
    Ready,
}

/// Told each time a supervisor replaces its worker, and how that ended.
pub type OnState = Box<dyn Fn(EngineState) + Send + Sync>;

/// A finished transcription.
pub struct Ran {
    pub transcript: Transcript,
    /// The decode stopped early, so the transcript may be missing its end.
    pub truncated: bool,
}

/// A finished stream.
pub struct Finalized {
    pub text: StreamText,
    pub truncated: bool,
}

/// A call a worker is answering.
struct InFlight {
    control: Arc<Control>,
    provisional: bool,
}

/// State a cancel reaches without waiting for the owner lock.
#[derive(Default)]
struct Shared {
    /// Bumped by every [`Supervisor::cancel`]. Work begun before the bump
    /// counts as cancelled.
    cancel_epoch: AtomicU64,
    /// Bumped by every [`Supervisor::interrupt`], which stops only the
    /// provisional work begun before it.
    interrupt_epoch: AtomicU64,
    /// The call in flight, if any. A cancel takes it and kills the worker.
    in_flight: Mutex<Option<InFlight>>,
    /// Device kind of the latest worker, which a CPU fallback changes.
    backend: Mutex<String>,
}

impl Shared {
    fn mark(&self) -> CancelMark {
        CancelMark {
            cancel: self.cancel_epoch.load(Ordering::SeqCst),
            interrupt: None,
        }
    }

    fn provisional_mark(&self) -> CancelMark {
        CancelMark {
            interrupt: Some(self.interrupt_epoch.load(Ordering::SeqCst)),
            ..self.mark()
        }
    }

    fn cancelled_since(&self, mark: CancelMark) -> bool {
        self.cancel_epoch.load(Ordering::SeqCst) != mark.cancel
    }

    fn interrupted_since(&self, mark: CancelMark) -> bool {
        mark.interrupt
            .is_some_and(|epoch| self.interrupt_epoch.load(Ordering::SeqCst) != epoch)
    }

    fn interrupt(&self) {
        self.interrupt_epoch.fetch_add(1, Ordering::SeqCst);
        if let Some(call) = &*lock_recovering(&self.in_flight) {
            if call.provisional {
                if let Ok(frame) = encode_request(&Request::Interrupt, None) {
                    call.control.send(frame);
                }
            }
        }
    }

    fn cancel(&self) {
        self.cancel_epoch.fetch_add(1, Ordering::SeqCst);
        // Taking the call tells the owner its worker was killed.
        if let Some(InFlight { control, .. }) = lock_recovering(&self.in_flight).take() {
            info!(
                "cancelling by stopping the transcription worker (pid {})",
                control.pid
            );
            control.kill_for_cancel();
        }
    }
}

/// Cancels one supervisor's work, its model load included. Made before the
/// supervisor, so a cancel can reach the load too.
#[derive(Clone, Default)]
pub struct Canceller(Arc<Shared>);

impl Canceller {
    pub fn mark(&self) -> CancelMark {
        self.0.mark()
    }

    /// See [`Supervisor::cancel`].
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

/// A point to cancel from: work given it counts as cancelled by any
/// [`Supervisor::cancel`] after it was taken, even work that starts later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelMark {
    cancel: u64,
    /// Set for provisional work, which an [`Supervisor::interrupt`] stops too.
    interrupt: Option<u64>,
}

/// Owns one transcribe.cpp worker for one model.
pub struct Supervisor {
    owner: Mutex<Owner>,
    shared: Arc<Shared>,
}

impl Supervisor {
    /// Start a worker and load the model in it. A cancel through `canceller`
    /// after `mark` stops the load. `on_state` hears of later workers only.
    pub fn start(
        spec: WorkerSpec,
        canceller: Canceller,
        mark: CancelMark,
        on_state: OnState,
    ) -> Result<(Self, LoadedInfo), EngineError> {
        let Canceller(shared) = canceller;
        let mut owner = Owner {
            spec,
            worker: None,
            failed: false,
            gpu_backend_error: false,
            on_state,
        };
        let info = owner.start(&shared, mark)?;
        let supervisor = Self {
            owner: Mutex::new(owner),
            shared,
        };
        Ok((supervisor, info))
    }

    /// The device kind the model runs on now: "cuda", "vulkan" or "cpu".
    pub fn backend(&self) -> String {
        lock_recovering(&self.shared.backend).clone()
    }

    pub fn cancel_mark(&self) -> CancelMark {
        self.shared.mark()
    }

    /// A mark for work that [`Self::interrupt`] may stop as well.
    pub fn provisional_mark(&self) -> CancelMark {
        self.shared.provisional_mark()
    }

    /// Transcribe 16 kHz mono PCM. A worker crash or hang is retried once in
    /// a fresh worker (on CPU if it was on the GPU).
    pub fn transcribe(
        &self,
        mark: CancelMark,
        pcm: &[f32],
        run: &RunOptions,
    ) -> Result<Ran, EngineError> {
        lock_recovering(&self.owner).transcribe(&self.shared, pcm, run, mark)
    }

    /// Begin a live stream. Other calls wait until its handle ends.
    pub fn stream(
        &self,
        mark: CancelMark,
        run: &RunOptions,
        stream: &StreamOptions,
    ) -> Result<StreamHandle<'_>, EngineError> {
        let mut owner = lock_recovering(&self.owner);
        owner.ensure_worker(&self.shared, mark)?;
        let request = Request::StreamBegin {
            run: run.clone(),
            stream: stream.clone(),
        };
        match owner.call_work(&self.shared, &request, None, CALL_FLOOR, mark) {
            Ok(Response::Ok) => Ok(StreamHandle {
                owner,
                shared: &self.shared,
                mark,
                pending_ms: 0,
                open: true,
            }),
            Ok(other) => Err(unexpected(&other).into()),
            Err(failure) => {
                if failure.worker_lost() {
                    owner.worker_lost("stream start", &failure);
                }
                Err(failure.into())
            }
        }
    }

    /// Stop the work in flight and any waiting its turn, by killing the busy
    /// worker. The next call starts a fresh one.
    pub fn cancel(&self) {
        self.shared.cancel();
    }

    /// Stop the provisional run in flight and any marked before now. The
    /// worker keeps its model, and stops at its next check between decode steps.
    pub fn interrupt(&self) {
        self.shared.interrupt();
    }
}

/// A live stream in the worker. Dropping it unfinalized resets the stream.
pub struct StreamHandle<'a> {
    owner: MutexGuard<'a, Owner>,
    shared: &'a Shared,
    /// Taken when the stream began; a later cancel stops it.
    mark: CancelMark,
    /// Audio fed but not yet committed; sizes the deadlines.
    pending_ms: i64,
    /// The worker still holds this stream.
    open: bool,
}

impl StreamHandle<'_> {
    /// Feed 16 kHz mono PCM. `Ok(Some(text))` when the text changed.
    pub fn feed(&mut self, pcm: &[f32]) -> Result<Option<StreamText>, EngineError> {
        if !self.open {
            return Err(EngineError::Failed("the stream was lost".to_string()));
        }
        let deadline = self
            .owner
            .deadlines()
            .audio(pcm.len() + ms_to_samples(self.pending_ms));
        match self
            .owner
            .call_work(self.shared, &Request::Feed, Some(pcm), deadline, self.mark)
        {
            Ok(Response::Fed { update, text }) => {
                self.pending_ms = pending_ms(&update);
                Ok(text)
            }
            Ok(other) => Err(unexpected(&other).into()),
            Err(failure) => {
                if failure.worker_lost() {
                    self.owner.worker_lost("stream feed", &failure);
                }
                // Gone after a crash, a hang or a cancel's kill.
                self.open = self.owner.worker.is_some();
                Err(failure.into())
            }
        }
    }

    /// Flush the stream and return its final text. `None` if it was lost,
    /// failed or cancelled.
    pub fn finalize(mut self) -> Option<Finalized> {
        if !self.open || self.shared.cancelled_since(self.mark) {
            return None;
        }
        let deadline = self.owner.deadlines().audio(ms_to_samples(self.pending_ms));
        let result =
            self.owner
                .call_work(self.shared, &Request::Finalize, None, deadline, self.mark);
        // Finalize ends the stream even when it fails; only a cancel may have
        // kept it from being sent, and dropping then resets it.
        self.open = matches!(result, Err(Failure::Cancelled));
        match result {
            Ok(Response::Finalized { text, truncated }) => {
                self.owner.run_succeeded();
                Some(Finalized { text, truncated })
            }
            Ok(other) => {
                error!("stream finalize failed: {}", unexpected(&other));
                None
            }
            Err(Failure::Cancelled) => None,
            Err(failure) => {
                error!("stream finalize failed: {failure}");
                if failure.worker_lost() {
                    self.owner.worker_lost("stream finalize", &failure);
                }
                None
            }
        }
    }
}

impl Drop for StreamHandle<'_> {
    fn drop(&mut self) {
        if !self.open || self.owner.worker.is_none() {
            return;
        }
        let reset = self.owner.call_work(
            self.shared,
            &Request::StreamReset,
            None,
            CALL_FLOOR,
            self.mark,
        );
        match reset {
            Ok(_) => {}
            // Expected when the stream already ended in the worker.
            Err(Failure::Remote(message)) => debug!("stream reset: {message}"),
            // The worker may still hold the stream; a fresh one won't.
            Err(Failure::Cancelled) => self.owner.worker = None,
            Err(failure) => {
                self.owner.worker_lost("stream reset", &failure);
            }
        }
    }
}

impl From<Failure> for EngineError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Cancelled => Self::Cancelled,
            other => Self::Failed(other.to_string()),
        }
    }
}

fn unexpected(response: &Response) -> Failure {
    Failure::Remote(format!(
        "unexpected transcription worker response: {response:?}"
    ))
}

/// A GPU worker failed this run, so every new worker is CPU-only.
pub fn gpu_unavailable() -> bool {
    GPU_UNAVAILABLE.load(Ordering::Acquire)
}

/// `reason` is logged when this changes the state.
fn mark_gpu_unavailable(reason: impl fmt::Display) {
    if !GPU_UNAVAILABLE.swap(true, Ordering::AcqRel) {
        warn!("transcription GPU marked unavailable: {reason}");
    }
}

// --- Owner -----------------------------------------------------------------

struct Owner {
    spec: WorkerSpec,
    /// Empty after a crash, hang or cancel; the next call starts a fresh one.
    worker: Option<Worker>,
    /// The last worker crashed or hung, rather than being cancelled.
    failed: bool,
    /// A GPU backend error since the last good run. The first only restarts
    /// the worker (a lost device is often a one-off driver reset); a second
    /// marks the GPU unavailable.
    gpu_backend_error: bool,
    on_state: OnState,
}

impl Owner {
    /// Start a worker and load the model in it; a cancel stops either step.
    fn start_worker(
        &self,
        shared: &Shared,
        mark: CancelMark,
        cpu_only: bool,
    ) -> Result<(Worker, LoadedInfo), Failure> {
        let mut worker = Worker::spawn(&self.spec, cpu_only).map_err(Failure::Spawn)?;
        match call_on(
            &mut worker,
            shared,
            &Request::Hello,
            None,
            HELLO_TIMEOUT,
            mark,
        )? {
            Response::Hello => {}
            other => return Err(unexpected(&other)),
        }
        let load = Request::Load {
            path: self.spec.model.clone(),
            backend: if cpu_only {
                Backend::Cpu
            } else {
                Backend::Auto
            },
        };
        match call_on(&mut worker, shared, &load, None, LOAD_TIMEOUT, mark)? {
            Response::Loaded(info) => {
                worker.info = Some(info.clone());
                Ok((worker, info))
            }
            other => Err(unexpected(&other)),
        }
    }

    /// Fill the slot with a loaded worker. A GPU worker lost on the way marks
    /// the GPU unavailable and is retried once CPU-only.
    fn start(&mut self, shared: &Shared, mark: CancelMark) -> Result<LoadedInfo, EngineError> {
        let started = Instant::now();
        let cpu_only = gpu_unavailable();
        let (worker, info) = match self.start_worker(shared, mark, cpu_only) {
            Ok(started) => started,
            Err(failure) if failure.worker_lost() && !cpu_only => {
                mark_gpu_unavailable(format!(
                    "a worker with GPU backends {failure} while loading '{}'",
                    self.spec.model.display()
                ));
                warn!("retrying in a CPU-only worker");
                self.start_worker(shared, mark, true)?
            }
            Err(failure) => return Err(failure.into()),
        };
        debug!(
            "worker (pid {}) spawned and loaded the model in {}ms",
            worker.control.pid,
            started.elapsed().as_millis()
        );
        self.worker = Some(worker);
        self.failed = false;
        lock_recovering(&shared.backend).clone_from(&info.backend);
        Ok(info)
    }

    /// A fresh worker if the last one died or was cancelled.
    fn ensure_worker(&mut self, shared: &Shared, mark: CancelMark) -> Result<(), EngineError> {
        if shared.cancelled_since(mark) {
            return Err(EngineError::Cancelled);
        }
        if self.worker.is_none() {
            info!("starting a fresh transcription worker for the loaded model");
            (self.on_state)(if self.failed {
                EngineState::Restarting
            } else {
                EngineState::Loading
            });
            let started = self.start(shared, mark);
            (self.on_state)(if started.is_ok() {
                EngineState::Ready
            } else {
                EngineState::Off
            });
            started?;
        }
        Ok(())
    }

    /// Drop a failed worker. On a GPU, mark the GPU unavailable, except after
    /// a first backend error. Returns whether it was on a GPU.
    fn worker_lost(&mut self, during: &str, failure: &Failure) -> bool {
        self.failed = true;
        // Dropping the handle reaps the process.
        let info = self.worker.take().and_then(|worker| worker.info.clone());
        match info {
            Some(info) if info.on_gpu => {
                if matches!(failure, Failure::Backend(_)) && !self.gpu_backend_error {
                    self.gpu_backend_error = true;
                    warn!(
                        "{failure} during {during} on GPU '{}' ({}); restarting the worker",
                        info.device, info.backend
                    );
                } else {
                    mark_gpu_unavailable(format!(
                        "{failure} during {during} on GPU '{}' ({})",
                        info.device, info.backend
                    ));
                }
                true
            }
            _ => false,
        }
    }

    /// Deadlines for the device the current worker's model runs on.
    fn deadlines(&self) -> Deadlines {
        Deadlines::for_device(self.worker_on_gpu())
    }

    fn worker_on_gpu(&self) -> bool {
        self.worker
            .as_ref()
            .and_then(|worker| worker.info.as_ref())
            .is_some_and(|info| info.on_gpu)
    }

    /// [`call_on`] the slot's worker, emptying the slot if it was killed.
    fn call_work(
        &mut self,
        shared: &Shared,
        request: &Request,
        pcm: Option<&[f32]>,
        deadline: Duration,
        mark: CancelMark,
    ) -> Result<Response, Failure> {
        let Some(worker) = self.worker.as_mut() else {
            return Err(Failure::Remote("the worker is gone".to_string()));
        };
        let result = call_on(worker, shared, request, pcm, deadline, mark);
        if worker.control.killed() {
            self.worker = None;
        }
        result
    }

    /// A run succeeded; a later backend error on the GPU is a new one.
    fn run_succeeded(&mut self) {
        if self.worker_on_gpu() {
            self.gpu_backend_error = false;
        }
    }

    /// Retry once after a crash, hang or backend error, on CPU if the GPU
    /// failed; a first GPU backend error retries on the GPU for free. A hang
    /// or backend error on CPU is final.
    fn transcribe(
        &mut self,
        shared: &Shared,
        pcm: &[f32],
        run: &RunOptions,
        mark: CancelMark,
    ) -> Result<Ran, EngineError> {
        let request = Request::Run {
            options: run.clone(),
        };
        let mut retried = false;
        loop {
            self.ensure_worker(shared, mark)?;
            let deadline = self.deadlines().run(pcm.len());
            match self.call_work(shared, &request, Some(pcm), deadline, mark) {
                Ok(Response::Transcript {
                    transcript,
                    truncated,
                }) => {
                    self.run_succeeded();
                    return Ok(Ran {
                        transcript,
                        truncated,
                    });
                }
                Ok(other) => return Err(unexpected(&other).into()),
                Err(failure) if failure.worker_lost() => {
                    let on_gpu = self.worker_lost("transcription", &failure);
                    let failed_on_cpu =
                        !on_gpu && matches!(failure, Failure::Hung(_) | Failure::Backend(_));
                    // Still allowed after a first backend error on the GPU.
                    let fresh_gpu = on_gpu && !gpu_unavailable();
                    if failed_on_cpu || (retried && !fresh_gpu) {
                        return Err(failure.into());
                    }
                    if fresh_gpu {
                        warn!("retrying the transcription in a fresh GPU worker");
                    } else {
                        warn!("retrying the transcription in a fresh worker");
                        retried = true;
                    }
                }
                Err(failure) => return Err(failure.into()),
            }
        }
    }
}

/// A call [`Supervisor::cancel`] can stop: `Cancelled` if a cancel came after
/// `mark`, with the worker marked killed if it may be dead. A provisional run
/// is also `Cancelled` by an interrupt, unless it finished first.
fn call_on(
    worker: &mut Worker,
    shared: &Shared,
    request: &Request,
    pcm: Option<&[f32]>,
    deadline: Duration,
    mark: CancelMark,
) -> Result<Response, Failure> {
    let frame = encode_request(request, pcm)?;
    let provisional = mark.interrupt.is_some() && matches!(request, Request::Run { .. });
    let sent = {
        // Under the lock cancel() takes after bumping the epoch: either this
        // sees the cancel, or the cancel sees this call and kills it.
        let mut in_flight = lock_recovering(&shared.in_flight);
        if shared.cancelled_since(mark) || (provisional && shared.interrupted_since(mark)) {
            return Err(Failure::Cancelled);
        }
        let sent = worker.control.send(frame);
        *in_flight = Some(InFlight {
            control: Arc::clone(&worker.control),
            provisional,
        });
        sent
    };
    let result = if sent {
        worker.wait(request, deadline)
    } else {
        Err(worker.died())
    };
    // Gone if cancel() took the call, which means it killed the worker.
    let killed = lock_recovering(&shared.in_flight).take().is_none();
    if killed || shared.cancelled_since(mark) {
        if result.as_ref().is_err_and(Failure::worker_lost) {
            worker.control.kill_for_cancel();
        }
        return Err(Failure::Cancelled);
    }
    result
}

fn pending_ms(update: &StreamUpdate) -> i64 {
    update
        .buffered_ms
        .max(update.input_received_ms - update.audio_committed_ms)
        .max(0)
}

#[cfg(test)]
#[path = "../../tests/unit/engine/supervisor.rs"]
mod tests;
