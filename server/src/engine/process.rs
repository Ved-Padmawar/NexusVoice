//! One worker process: spawning it, framing calls over its pipes, reading
//! its answers and logs, and reaping it. [`super::supervisor`] decides what
//! to call and when to replace it.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use log::{debug, error, warn, Level};

use super::protocol::{encode_message, read_message, LoadedInfo, Request, Response};
use super::supervisor::WorkerSpec;
use super::worker::LOG_LINE_PREFIX;
use super::{APP_DATA_FLAG, CPU_ONLY_FLAG, LOG_LEVEL_ENV, WORKER_FLAG};
use crate::sync::lock_recovering;

/// How long a worker gets to exit after its stdin closes before it's killed.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
/// Native stderr lines kept for crash reports (e.g. a `GGML_ASSERT` message).
const STDERR_TAIL_LINES: usize = 64;

/// How a call to the worker failed.
#[derive(Debug)]
pub(super) enum Failure {
    /// The worker process could not be started.
    Spawn(io::Error),
    /// transcribe.cpp returned an error; the worker is fine.
    Remote(String),
    /// The worker exited: its exit status and last native output.
    Crashed(String),
    /// The worker missed its deadline and was killed.
    Hung(Duration),
    /// A backend error (e.g. a lost GPU device) that may fail every later run.
    Backend(String),
    Cancelled,
}

impl Failure {
    /// Whether the worker is gone, or can't be trusted with another run.
    pub(super) fn worker_lost(&self) -> bool {
        matches!(self, Self::Crashed(_) | Self::Hung(_) | Self::Backend(_))
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(e) => write!(f, "failed to start the transcription worker: {e}"),
            Self::Remote(message) => f.write_str(message),
            Self::Crashed(detail) => write!(f, "transcription worker crashed ({detail})"),
            Self::Hung(t) => write!(f, "transcription worker did not respond within {t:?}"),
            Self::Backend(message) => write!(f, "transcription backend failed ({message})"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

/// The parts of a worker other threads touch. All writes go through one
/// writer thread, so frames never interleave.
pub(super) struct Control {
    pub(super) pid: u32,
    child: Mutex<Child>,
    stdin: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    /// Killed by a cancel, so its exit is expected.
    killed: AtomicBool,
    /// Wakes the call waiting on this worker.
    wake: mpsc::Sender<Event>,
}

/// What a call waiting on a worker can receive.
enum Event {
    Response(Response),
    /// The worker's output closed: it exited or crashed.
    Closed,
    Cancelled,
}

impl Control {
    pub(super) fn send(&self, frame: Vec<u8>) -> bool {
        lock_recovering(&self.stdin)
            .as_ref()
            .is_some_and(|stdin| stdin.send(frame).is_ok())
    }

    /// Closing stdin tells the worker to exit (it ends on EOF).
    fn close_stdin(&self) {
        lock_recovering(&self.stdin).take();
    }

    fn kill(&self) {
        let _ = lock_recovering(&self.child).kill();
    }

    /// Kill, and release the waiting call now: a process stuck in a driver
    /// may hold its output open long after the kill.
    pub(super) fn kill_for_cancel(&self) {
        self.killed.store(true, Ordering::SeqCst);
        self.kill();
        let _ = self.wake.send(Event::Cancelled);
    }

    pub(super) fn killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst)
    }
}

/// One worker process. Dropping it closes stdin, kills the worker if it
/// outlives [`SHUTDOWN_GRACE`], and reaps it.
pub(super) struct Worker {
    pub(super) control: Arc<Control>,
    events: mpsc::Receiver<Event>,
    stderr_done: mpsc::Receiver<()>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    /// Set once a model is loaded.
    pub(super) info: Option<LoadedInfo>,
}

impl Worker {
    /// Start a worker process. A `cpu_only` one runs no GPU driver code.
    pub(super) fn spawn(spec: &WorkerSpec, cpu_only: bool) -> io::Result<Self> {
        let mut command = Command::new(&spec.exe);
        #[cfg(target_os = "linux")]
        if let Some(arg0) = std::env::args_os().next() {
            // Keep `ps` showing the app's own path rather than /proc/self/exe.
            use std::os::unix::process::CommandExt;
            command.arg0(arg0);
        }
        command.arg(WORKER_FLAG);
        if cpu_only {
            command.arg(CPU_ONLY_FLAG);
        }
        command
            .arg(APP_DATA_FLAG)
            .arg(&spec.app_data_dir)
            .env(LOG_LEVEL_ENV, log::max_level().as_str())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let pid = child.id();
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let (stdin_tx, frames) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let (stderr_done_tx, stderr_done) = mpsc::channel();
        // Built before the threads so a failure below still reaps the child.
        let worker = Self {
            control: Arc::new(Control {
                pid,
                child: Mutex::new(child),
                stdin: Mutex::new(Some(stdin_tx)),
                killed: AtomicBool::new(false),
                wake: event_tx.clone(),
            }),
            events,
            stderr_done,
            stderr_tail: Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL_LINES))),
            info: None,
        };

        thread::Builder::new()
            .name("transcribe-worker-in".into())
            .spawn(move || write_frames(stdin, &frames))?;
        thread::Builder::new()
            .name("transcribe-worker-out".into())
            .spawn(move || read_responses(stdout, &event_tx))?;
        // Always drain stderr: a full pipe would block the worker.
        let tail = Arc::clone(&worker.stderr_tail);
        thread::Builder::new()
            .name("transcribe-worker-err".into())
            .spawn(move || {
                // Raw bytes: native code may write non-UTF-8, which would end
                // `lines()` and lose the abort message.
                for line in BufReader::new(stderr).split(b'\n') {
                    let Ok(line) = line else { break };
                    let line = String::from_utf8_lossy(&line);
                    let line = line.strip_suffix('\r').unwrap_or(&line).to_string();
                    forward_worker_log(&line);
                    let mut tail = lock_recovering(&tail);
                    if tail.len() == STDERR_TAIL_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(line);
                }
                let _ = stderr_done_tx.send(());
            })?;

        debug!(
            "started {}transcription worker (pid {pid})",
            if cpu_only { "CPU-only " } else { "" },
        );
        Ok(worker)
    }

    /// Wait for the response to `request`, already sent.
    pub(super) fn wait(
        &mut self,
        request: &Request,
        deadline: Duration,
    ) -> Result<Response, Failure> {
        match self.events.recv_timeout(deadline) {
            Ok(Event::Response(Response::Error(message))) => Err(Failure::Remote(message)),
            Ok(Event::Response(Response::BackendError(message))) => Err(Failure::Backend(message)),
            Ok(Event::Cancelled | Event::Response(Response::Interrupted)) => {
                Err(Failure::Cancelled)
            }
            Ok(Event::Response(response)) => Ok(response),
            Ok(Event::Closed) | Err(mpsc::RecvTimeoutError::Disconnected) => Err(self.died()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.control.kill();
                let tail = self.native_tail();
                error!(
                    "transcription worker (pid {}) did not answer {} within {deadline:?}; killed it{}",
                    self.control.pid,
                    request_name(request),
                    if tail.is_empty() {
                        String::new()
                    } else {
                        format!(". Native output before the hang:\n{}", tail.join("\n"))
                    }
                );
                Err(Failure::Hung(deadline))
            }
        }
    }

    /// The worker's stdout closed: collect its exit status and last output.
    pub(super) fn died(&mut self) -> Failure {
        if self.control.killed() {
            return Failure::Cancelled;
        }
        // Let the stderr thread catch the final lines (the abort message).
        let _ = self.stderr_done.recv_timeout(Duration::from_secs(1));
        let status = {
            let mut child = lock_recovering(&self.control.child);
            if let Some(status) = wait_exit(&mut child, Duration::from_secs(1)) {
                status.to_string()
            } else {
                let _ = child.kill();
                "unresponsive after closing its output; killed".to_string()
            }
        };
        let tail = self.native_tail();
        if tail.is_empty() {
            error!(
                "transcription worker (pid {}) died: {status}",
                self.control.pid
            );
        } else {
            error!(
                "transcription worker (pid {}) died: {status}. Native output before exit:\n{}",
                self.control.pid,
                tail.join("\n")
            );
        }
        Failure::Crashed(match tail.last() {
            Some(last) => format!("{status}: {last}"),
            None => status,
        })
    }

    /// Recent raw native output, without the already re-logged log lines.
    fn native_tail(&self) -> Vec<String> {
        lock_recovering(&self.stderr_tail)
            .iter()
            .filter(|line| !line.starts_with(LOG_LINE_PREFIX))
            .cloned()
            .collect()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.control.close_stdin();
        let mut child = lock_recovering(&self.control.child);
        // A cancelled worker was already killed, so it gets no grace.
        if !self.control.killed() {
            if wait_exit(&mut child, SHUTDOWN_GRACE).is_some() {
                return;
            }
            warn!(
                "transcription worker (pid {}) did not exit within {SHUTDOWN_GRACE:?}; killing it",
                self.control.pid
            );
            let _ = child.kill();
        }
        if !matches!(child.try_wait(), Ok(Some(_))) {
            // It may be stuck in a driver call: reap it off-thread.
            drop(child);
            let control = Arc::clone(&self.control);
            let _ = thread::Builder::new()
                .name("transcribe-worker-reap".into())
                .spawn(move || {
                    let _ = lock_recovering(&control.child).wait();
                });
        }
    }
}

/// Wait up to `timeout` for `child` to exit. `None` if it is still running.
fn wait_exit(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => return None,
        }
    }
}

/// The file the app started from and its device and inode; see
/// [`worker_exe`]. `None` skips the check.
#[cfg(unix)]
static LAUNCHED_EXE: std::sync::OnceLock<Option<(PathBuf, (u64, u64))>> =
    std::sync::OnceLock::new();

#[cfg(unix)]
fn file_id(path: &std::path::Path) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path)?;
    Ok((metadata.dev(), metadata.ino()))
}

/// Must run before an update can replace the file, so at startup.
pub fn record_launched_exe() {
    #[cfg(unix)]
    LAUNCHED_EXE.get_or_init(|| {
        std::env::current_exe()
            .and_then(|path| {
                let id = file_id(&path)?;
                Ok((path, id))
            })
            .inspect_err(|e| warn!("could not identify the app's executable: {e}"))
            .ok()
    });
}

/// The executable a worker runs: this very binary, so both agree on the
/// protocol and backend libraries. If an update replaced the file (Windows
/// locks it; Linux uses `/proc/self/exe`), refuse until a restart.
pub fn worker_exe() -> io::Result<PathBuf> {
    #[cfg(unix)]
    if let Some((path, launched)) = LAUNCHED_EXE.get().and_then(Option::as_ref) {
        if file_id(path).ok().as_ref() != Some(launched) {
            return Err(io::Error::other(
                "the server was updated or moved while it was running; restart it",
            ));
        }
    }
    #[cfg(target_os = "linux")]
    return Ok(PathBuf::from("/proc/self/exe"));
    #[cfg(not(target_os = "linux"))]
    std::env::current_exe()
}

pub(super) fn encode_request(request: &Request, pcm: Option<&[f32]>) -> Result<Vec<u8>, Failure> {
    encode_message(request, pcm)
        .map_err(|e| Failure::Remote(format!("failed to encode request: {e}")))
}

fn write_frames(mut stdin: ChildStdin, frames: &mpsc::Receiver<Vec<u8>>) {
    // Ends when the handle closes stdin (dropping it here sends EOF) or the
    // worker is gone.
    for frame in frames {
        if stdin
            .write_all(&frame)
            .and_then(|()| stdin.flush())
            .is_err()
        {
            break;
        }
    }
}

fn read_responses(stdout: ChildStdout, events: &mpsc::Sender<Event>) {
    let mut stdout = BufReader::new(stdout);
    loop {
        match read_message::<Response>(&mut stdout) {
            Ok(Some((response, _))) => {
                if events.send(Event::Response(response)).is_err() {
                    return;
                }
            }
            Ok(None) => break,
            Err(e) => {
                error!("transcription worker protocol error: {e}");
                break;
            }
        }
    }
    // Explicit: the control's waker keeps the channel itself open.
    let _ = events.send(Event::Closed);
}

fn request_name(request: &Request) -> &'static str {
    match request {
        Request::Hello => "hello",
        Request::Load { .. } => "model load",
        Request::Run { .. } => "transcription",
        Request::StreamBegin { .. } => "stream begin",
        Request::Feed => "stream feed",
        Request::Finalize => "stream finalize",
        Request::StreamReset => "stream reset",
        Request::Interrupt => "interrupt",
    }
}

/// Re-log a worker stderr line in the parent. Structured lines keep their
/// level; anything else is raw native output, kept for crash reports.
fn forward_worker_log(line: &str) {
    const TARGET: &str = "transcribe_worker";
    if let Some(rest) = line.strip_prefix(LOG_LINE_PREFIX) {
        let mut parts = rest.splitn(3, '\t');
        if let (Some(level), Some(target), Some(message)) =
            (parts.next(), parts.next(), parts.next())
        {
            let level = level.parse::<Level>().unwrap_or(Level::Info);
            log::log!(target: TARGET, level, "[{target}] {message}");
            return;
        }
    }
    debug!(target: TARGET, "{line}");
}
