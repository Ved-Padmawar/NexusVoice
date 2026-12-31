//! Microphone capture, held open across recordings.
//!
//! Opening a capture device is slow — WASAPI takes a beat, Bluetooth headsets
//! far longer — so opening one per recording clipped the first words. The device
//! is opened once and kept, paused after a while unless the user chose otherwise;
//! a recording only *arms* it, a single atomic store, so capture begins on the
//! very next callback.
//! The supervisor grants the arm only once the requested device is open, so a
//! stale "Default" stream can't feed the new recording.
//!
//! `cpal::Stream` is `!Send`, so it lives on a dedicated thread driven by a
//! command channel.

use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
    mpsc, Arc, Condvar, Mutex,
};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{ErrorKind, SampleFormat};

use crate::audio::{waveform::BANDS, RecordingBuffer, WaveformMeter};
use crate::settings::MicWhenIdle;
use crate::sync::lock_recovering;

/// How long a stream keeps listening with nothing recording. Long enough to cover
/// back-to-back dictation, short enough that the OS mic indicator doesn't stay
/// lit after the user has moved on.
const IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Post-roll after the hotkey is released: cpal has samples in flight, and
/// trailing speech lands a beat late.
const POST_ROLL: std::time::Duration = std::time::Duration::from_millis(200);

/// How long a paused stream has to deliver again before it is opened afresh.
const RESUME_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(250);

/// Supervisor tick — bounds how long the idle check waits.
const TICK: std::time::Duration = std::time::Duration::from_millis(100);

/// Conversion helper: normalize any cpal sample type to f32 in [-1.0, 1.0].
pub trait ToF32 {
    fn to_f32(self) -> f32;
}

impl ToF32 for f32 {
    fn to_f32(self) -> f32 {
        self
    }
}

impl ToF32 for i16 {
    fn to_f32(self) -> f32 {
        f32::from(self) / f32::from(Self::MAX)
    }
}

impl ToF32 for u16 {
    fn to_f32(self) -> f32 {
        (f32::from(self) / f32::from(Self::MAX)).mul_add(2.0, -1.0)
    }
}

/// A selectable input device. Identical mics share a `name`, never an `id`.
#[derive(Debug, Clone)]
pub struct InputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// True if the device can actually capture — the reliable signal, unlike
/// name matching which is locale-dependent and drops real USB/headset mics.
#[allow(deprecated)]
fn is_capture_capable(device: &cpal::Device) -> bool {
    device.default_input_config().is_ok()
        || device
            .supported_input_configs()
            .is_ok_and(|mut cfgs| cfgs.next().is_some())
}

/// cpal 0.18 device name (full WASAPI `FriendlyName` on Windows).
pub(super) fn device_name(device: &cpal::Device) -> Option<String> {
    device.description().ok().map(|d| d.name().to_string())
}

/// Stable endpoint id as `host:device`, e.g. `wasapi:{0.0.1…}`.
pub(super) fn device_id(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.to_string())
}

/// ALSA's `null` PCM captures endless silence; it is never a microphone.
fn is_null_pcm(device: &cpal::Device) -> bool {
    #[cfg(target_os = "linux")]
    return device
        .id()
        .is_ok_and(|id| id.host() == cpal::HostId::Alsa && id.id() == "null");
    #[cfg(not(target_os = "linux"))]
    {
        let _ = device;
        false
    }
}

fn describe(device: &cpal::Device) -> Option<(String, String)> {
    Some((device_id(device)?, device_name(device)?))
}

/// Enumerate usable input devices, validated by capability rather than name.
/// The OS default is kept and marked.
pub fn list_input_devices() -> Vec<InputDevice> {
    use cpal::traits::HostTrait;

    let host = cpal::default_host();
    let default = host.default_input_device().as_ref().and_then(describe);
    let default_id = default.as_ref().map(|(id, _)| id.as_str());

    let mut listed = Vec::new();
    if let Ok(devices) = host.input_devices() {
        for device in devices.filter(|device| !is_null_pcm(device)) {
            let Some(entry) = describe(&device) else {
                continue;
            };
            // Keep the default unconditionally so the user's mic is never missing.
            if default_id == Some(entry.0.as_str()) || is_capture_capable(&device) {
                listed.push(entry);
            }
        }
    }

    // ALSA lists one mic under several PCM ids (`hw:`, `plughw:`); elsewhere a
    // shared name means separate mics.
    collapse_devices(listed, default, cfg!(target_os = "linux"))
}

/// Build the device list from `(id, name)` pairs: drop repeats (by name when
/// `merge_same_name`, else by id), mark the OS default, and fail open to the
/// default alone when nothing enumerated so the picker is never empty.
fn collapse_devices(
    listed: Vec<(String, String)>,
    default: Option<(String, String)>,
    merge_same_name: bool,
) -> Vec<InputDevice> {
    let default_id = default.as_ref().map(|(id, _)| id.clone());
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (id, name) in listed {
        let is_default = default_id.as_deref() == Some(id.as_str());
        let key = if merge_same_name {
            name.clone()
        } else {
            id.clone()
        };
        if seen.insert(key) {
            out.push(InputDevice {
                id,
                name,
                is_default,
            });
        } else if is_default {
            // The default may be a merged alias.
            if let Some(kept) = out.iter_mut().find(|d| d.name == name) {
                kept.is_default = true;
            }
        }
    }
    if out.is_empty() {
        if let Some((id, name)) = default {
            out.push(InputDevice {
                id,
                name,
                is_default: true,
            });
        }
    }
    out
}

/// Id of the OS default input device right now.
fn default_input_id() -> Option<String> {
    use cpal::traits::HostTrait;
    cpal::default_host()
        .default_input_device()
        .as_ref()
        .and_then(device_id)
}

/// Resolve the device to capture from: the preferred one if still present,
/// otherwise the OS default so recording never breaks when a mic is unplugged.
fn resolve_input_device(
    host: &cpal::Host,
    preferred: Option<&str>,
) -> Result<cpal::Device, String> {
    use cpal::traits::HostTrait;
    if let Some(want) = preferred {
        if let Ok(mut devices) = host.input_devices() {
            if let Some(device) = devices.find(|d| device_id(d).as_deref() == Some(want)) {
                return Ok(device);
            }
        }
        log::warn!("preferred input device '{want}' unavailable — using default");
    }
    host.default_input_device()
        .ok_or_else(|| "no input device available".to_string())
}

/// True for a `host:device` id; older versions saved the name instead.
pub fn is_device_id(saved: &str) -> bool {
    saved.parse::<cpal::DeviceId>().is_ok()
}

enum Command {
    /// Open the device and leave it paused.
    Prepare(Option<String>),
    Open(Option<String>),
    Close,
    Shutdown,
}

const DISARMED: u8 = 0;
const ARM_REQUESTED: u8 = 1;
const ARMED: u8 = 2;
/// Still the recording's, but samples are dropped.
const PAUSED: u8 = 3;

const DEFAULT_RATE: u32 = 44_100;

/// State the audio callback touches, shared with the supervisor thread.
struct Shared {
    /// Samples are appended only while [`ARMED`].
    armed: AtomicU8,
    buffer: Mutex<RecordingBuffer>,
    waveform: WaveformMeter,
    rate: AtomicU32,
    /// Signalled on the first sample after arming.
    ready: Arc<(Mutex<bool>, Condvar)>,
    /// Notified on every disarm.
    disarmed: (Mutex<()>, Condvar),
    /// Why the device failed to open or died; cleared when taken.
    last_error: Mutex<Option<String>>,
    /// The open stream hit a fatal error and delivers nothing more.
    dead: AtomicBool,
    /// Callbacks so far, whether or not they were recorded.
    delivered: AtomicU32,
    /// A paused stream is being tried; if it fails, a fresh one takes over.
    resuming: AtomicBool,
    when_idle: Mutex<MicWhenIdle>,
}

impl Shared {
    fn captures(&self) -> bool {
        self.armed.load(Ordering::SeqCst) == ARMED
    }

    /// Nothing unless it is still `from`.
    fn change_armed(&self, from: u8, to: u8) {
        let _ = self
            .armed
            .compare_exchange(from, to, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// The stream delivers nothing more: fail any start waiting on its sound.
    fn stream_died(&self, error: String) {
        self.dead.store(true, Ordering::SeqCst);
        if !self.resuming.load(Ordering::SeqCst) {
            *lock_recovering(&self.last_error) = Some(error);
            release_ready(self);
        }
    }
}

/// The persistent capture stream. The recorder holds one for the app's life.
pub struct MicStream {
    shared: Arc<Shared>,
    tx: Mutex<Option<mpsc::Sender<Command>>>,
}

impl MicStream {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                armed: AtomicU8::new(DISARMED),
                buffer: Mutex::default(),
                waveform: WaveformMeter::new(DEFAULT_RATE),
                rate: AtomicU32::new(DEFAULT_RATE),
                ready: Arc::new((Mutex::new(false), Condvar::new())),
                disarmed: (Mutex::new(()), Condvar::new()),
                last_error: Mutex::new(None),
                dead: AtomicBool::new(false),
                delivered: AtomicU32::new(0),
                resuming: AtomicBool::new(false),
                when_idle: Mutex::default(),
            }),
            tx: Mutex::new(None),
        }
    }

    /// What to do with the device after [`IDLE_TIMEOUT`].
    pub fn set_when_idle(&self, choice: MicWhenIdle) {
        *lock_recovering(&self.shared.when_idle) = choice;
    }

    /// Set the device up without listening, so the first recording starts at once.
    pub fn prepare(&self, preferred: Option<String>) {
        self.send(Command::Prepare(preferred));
    }

    /// Open the device. A no-op when the same device is already open, so it is
    /// safe to call per recording.
    pub fn warm_up(&self, preferred: Option<String>) {
        self.send(Command::Open(preferred));
    }

    /// Starts the supervisor thread on first use.
    fn send(&self, command: Command) {
        let mut slot = lock_recovering(&self.tx);
        if slot.is_none() {
            let (tx, rx) = mpsc::channel();
            let shared = Arc::clone(&self.shared);
            std::thread::spawn(move || supervise(&rx, &shared));
            *slot = Some(tx);
        }
        if let Some(tx) = slot.as_ref() {
            let _ = tx.send(command);
        }
    }

    /// Request capture into an empty buffer; the next [`MicStream::warm_up`]
    /// grants it. Wait on [`MicStream::ready_signal`] for the first sample.
    pub fn arm(&self) {
        self.read(|audio| audio.reset(self.sample_rate() as usize));
        // Drop a stale error so it can't abort this recording.
        *lock_recovering(&self.shared.last_error) = None;
        *lock_recovering(&self.shared.ready.0) = false;
        self.shared.armed.store(ARM_REQUESTED, Ordering::SeqCst);
    }

    /// Drop what is heard until [`MicStream::resume`].
    pub fn pause(&self) {
        self.shared.change_armed(ARMED, PAUSED);
    }

    pub fn resume(&self) {
        self.shared.change_armed(PAUSED, ARMED);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.armed.load(Ordering::SeqCst) == PAUSED
    }

    pub fn sample_rate(&self) -> u32 {
        self.shared.rate.load(Ordering::SeqCst)
    }

    /// Use the recording's audio, which holds up capture meanwhile.
    pub fn read<R>(&self, read: impl FnOnce(&mut RecordingBuffer) -> R) -> R {
        read(&mut lock_recovering(&self.shared.buffer))
    }

    pub fn levels(&self) -> [f32; BANDS] {
        self.shared.waveform.levels()
    }

    /// Counts a pending request: the recording owns the device.
    pub fn is_armed(&self) -> bool {
        self.shared.armed.load(Ordering::SeqCst) != DISARMED
    }

    /// The stream died and is delivering nothing; cleared by the next open.
    pub fn is_dead(&self) -> bool {
        self.shared.dead.load(Ordering::SeqCst)
    }

    /// Stop capturing immediately, with no post-roll.
    pub fn disarm(&self) {
        self.shared.armed.store(DISARMED, Ordering::SeqCst);
        let (lock, cvar) = &self.shared.disarmed;
        let _held = lock_recovering(lock);
        cvar.notify_all();
    }

    /// Wait up to `timeout`, returning as soon as the recording releases the
    /// device.
    pub fn wait_while_armed(&self, timeout: std::time::Duration) {
        let (lock, cvar) = &self.shared.disarmed;
        let _held = cvar
            .wait_timeout_while(lock_recovering(lock), timeout, |()| self.is_armed())
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }

    /// Stop capturing after the post-roll, so trailing speech still lands.
    /// Blocking — call it off the async runtime.
    pub fn disarm_after_post_roll(&self) {
        std::thread::sleep(POST_ROLL);
        self.disarm();
    }

    pub fn ready_signal(&self) -> Arc<(Mutex<bool>, Condvar)> {
        Arc::clone(&self.shared.ready)
    }

    /// Error from the last open attempt or the live stream, if one failed.
    pub fn take_error(&self) -> Option<String> {
        lock_recovering(&self.shared.last_error).take()
    }

    /// Release the device — the selected input changed, or the app is exiting.
    pub fn close(&self) {
        self.disarm();
        if let Some(tx) = lock_recovering(&self.tx).as_ref() {
            let _ = tx.send(Command::Close);
        }
    }

    pub fn shutdown(&self) {
        self.disarm();
        if let Some(tx) = lock_recovering(&self.tx).take() {
            let _ = tx.send(Command::Shutdown);
        }
    }
}

struct OpenMic {
    stream: cpal::Stream,
    /// What was asked for; `None` follows the OS default.
    preferred: Option<String>,
    /// The device it captures from, which for "Default" is whatever the OS
    /// default was when it opened.
    id: Option<String>,
    paused: bool,
}

impl OpenMic {
    fn open(shared: &Arc<Shared>, preferred: Option<String>) -> Result<Self, String> {
        let (stream, id) = open_stream(shared, preferred.as_deref())?;
        Ok(Self {
            stream,
            preferred,
            id,
            paused: true,
        })
    }

    fn listen(&mut self) -> Result<(), String> {
        self.stream
            .play()
            .map_err(|e| format!("failed to start stream: {e}"))?;
        self.paused = false;
        Ok(())
    }

    fn captures_from(&self, preferred: Option<&str>) -> bool {
        self.preferred.as_deref() == preferred
            && (preferred.is_some() || self.id == default_input_id())
    }

    /// Whether it is delivering sound, resuming it if it was paused.
    fn delivers(&mut self, shared: &Shared) -> bool {
        if self.paused {
            self.paused = !resume(&self.stream, shared);
        }
        !self.paused && !shared.dead.load(Ordering::SeqCst)
    }
}

/// Owns the `!Send` `cpal::Stream` and services commands, pausing or releasing
/// an idle device after [`IDLE_TIMEOUT`].
fn supervise(rx: &mpsc::Receiver<Command>, shared: &Arc<Shared>) {
    let mut mic: Option<OpenMic> = None;
    let mut idle_since = std::time::Instant::now();

    loop {
        match rx.recv_timeout(TICK) {
            Ok(Command::Prepare(preferred)) => {
                drop(mic.take());
                shared.dead.store(false, Ordering::SeqCst);
                mic = OpenMic::open(shared, preferred)
                    .inspect_err(|e| log::warn!("microphone not ready ahead of time: {e}"))
                    .ok();
            }
            Ok(Command::Open(preferred)) => {
                shared.resuming.store(true, Ordering::SeqCst);
                // Reopening the same device would throw away a warm stream,
                // unless "Default" now names a different OS device.
                let warm = mic
                    .take()
                    .filter(|mic| mic.captures_from(preferred.as_deref()))
                    .and_then(|mut mic| mic.delivers(shared).then_some(mic));
                shared.resuming.store(false, Ordering::SeqCst);
                let opened = if let Some(mic) = warm {
                    Ok(mic)
                } else {
                    // The old stream is gone, so only the new one can set it.
                    shared.dead.store(false, Ordering::SeqCst);
                    OpenMic::open(shared, preferred).and_then(|mut mic| mic.listen().map(|()| mic))
                };
                match opened {
                    Ok(open) => {
                        mic = Some(open);
                        idle_since = std::time::Instant::now();
                        grant_arm(shared);
                    }
                    Err(e) => {
                        log::error!("microphone open failed: {e}");
                        *lock_recovering(&shared.last_error) = Some(e);
                        release_ready(shared);
                    }
                }
            }
            Ok(Command::Close) => drop(mic.take()),
            Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let when_idle = *lock_recovering(&shared.when_idle);
                if mic.is_some() && shared.dead.load(Ordering::SeqCst) {
                    log::warn!("releasing dead microphone stream");
                    drop(mic.take());
                } else if shared.armed.load(Ordering::SeqCst) != DISARMED {
                    idle_since = std::time::Instant::now();
                } else if idle_since.elapsed() >= IDLE_TIMEOUT {
                    mic = mic.and_then(|mic| rest(mic, when_idle));
                }
            }
        }
    }
}

fn rest(mut mic: OpenMic, when_idle: MicWhenIdle) -> Option<OpenMic> {
    match when_idle {
        MicWhenIdle::KeepOpen => Some(mic),
        MicWhenIdle::Pause => {
            if !mic.paused {
                log::debug!("pausing idle microphone stream");
                mic.paused = mic.stream.pause().is_ok();
            }
            // One that cannot pause is released, so it never stays listening.
            mic.paused.then_some(mic)
        }
        MicWhenIdle::Close => {
            log::debug!("releasing idle microphone stream");
            None
        }
    }
}

/// True once the paused `stream` delivers again. The second callback cannot be
/// sound left over from before the pause.
fn resume(stream: &cpal::Stream, shared: &Shared) -> bool {
    let before = shared.delivered.load(Ordering::SeqCst);
    if stream.play().is_err() {
        return false;
    }
    let deadline = std::time::Instant::now() + RESUME_TIMEOUT;
    while std::time::Instant::now() < deadline && !shared.dead.load(Ordering::SeqCst) {
        if shared.delivered.load(Ordering::SeqCst).wrapping_sub(before) >= 2 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    false
}

/// A disarm since the request wins.
fn grant_arm(shared: &Shared) {
    shared.change_armed(ARM_REQUESTED, ARMED);
}

/// Unblock a start that is waiting on the first sample which will never come.
fn release_ready(shared: &Shared) {
    let (lock, cvar) = &*shared.ready;
    *lock_recovering(lock) = true;
    cvar.notify_all();
}

/// Open the preferred device, paused, returning the stream and the id of the device it captures from.
fn open_stream(
    shared: &Arc<Shared>,
    preferred: Option<&str>,
) -> Result<(cpal::Stream, Option<String>), String> {
    let host = cpal::default_host();
    let device = resolve_input_device(&host, preferred)?;

    let config = device
        .default_input_config()
        .map_err(|e| format!("failed to get input config: {e}"))?;

    let channels = config.channels() as usize;
    let sample_rate = config.sample_rate();
    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();

    shared.rate.store(sample_rate, Ordering::SeqCst);
    shared.waveform.reset(sample_rate);

    let stream = match sample_format {
        SampleFormat::F32 => build_stream::<f32>(&device, &stream_config, channels, shared)?,
        SampleFormat::I16 => build_stream::<i16>(&device, &stream_config, channels, shared)?,
        SampleFormat::U16 => build_stream::<u16>(&device, &stream_config, channels, shared)?,
        fmt => return Err(format!("unsupported sample format: {fmt:?}")),
    };

    Ok((stream, device_id(&device)))
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    shared: &Arc<Shared>,
) -> Result<cpal::Stream, String>
where
    T: cpal::Sample + cpal::SizedSample + ToF32,
{
    let cb = Arc::clone(shared);
    let on_err = Arc::clone(shared);
    device
        .build_input_stream(
            *config,
            move |data: &[T], _| {
                cb.delivered.fetch_add(1, Ordering::SeqCst);
                let mut buf = lock_recovering(&cb.buffer);
                // Checked under the buffer lock: a reader that sees `armed`
                // off and then takes the lock has every sample this recording got.
                if !cb.captures() {
                    return;
                }
                // Downmix straight into the shared buffer, then hand the newly
                // appended slice to the waveform meter.
                let start = buf.len();
                if channels == 1 {
                    buf.extend(data.iter().map(|s| s.to_f32()));
                } else {
                    buf.extend(data.chunks(channels).map(|frame| {
                        #[allow(clippy::cast_precision_loss)]
                        let n = channels as f32; // channels ≤ 8 in practice, no real precision loss
                        frame.iter().map(|s| s.to_f32()).sum::<f32>() / n
                    }));
                }
                for appended in buf.slices_from(start) {
                    cb.waveform.push(appended);
                }
                drop(buf);
                // First sample of this recording — unblock the start wait.
                let (rlock, rcvar) = &*cb.ready;
                if let Ok(mut r) = rlock.lock() {
                    if !*r {
                        *r = true;
                        rcvar.notify_all();
                    }
                }
            },
            move |err| {
                // Xrun (a dropped buffer, common on WASAPI at stream start) and
                // DeviceChanged leave the stream live — tearing down here would
                // lose the whole dictation.
                if matches!(err.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged) {
                    log::warn!("cpal stream glitch (continuing): {err}");
                    return;
                }
                log::error!("cpal stream error: {err}");
                on_err.stream_died(err.to_string());
            },
            None,
        )
        .map_err(|e| format!("failed to build input stream: {e}"))
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // asserts compare exact-representable values
#[path = "../../tests/unit/audio/capture.rs"]
mod tests;
