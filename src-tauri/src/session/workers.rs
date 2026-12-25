//! Background work for the recording in progress: the waveform feed and the
//! decoders that run while the user speaks.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::audio::{waveform::BANDS, MicStream, RecordingBuffer, WaveformMeter};
use crate::bridge::events::{
    PillWaveform, TranscriptionPartial, TranscriptionPartialEnd, TranscriptionWarning,
};
use crate::models::cache::EngineCache;
use crate::models::decode::{LocalAgreementSession, Streamed};
use crate::models::preprocess::To16k;
use crate::models::vad::SilenceGate;
use crate::server::dictation::Answer;
use crate::server::Server;
use crate::settings::Settings;
use crate::sync::lock_recovering;

/// Poll cadence of both decode workers. Local agreement decodes only once its
/// minimum-new-audio gate opens; polling is just the check.
const STREAM_POLL: Duration = Duration::from_millis(200);

/// Waveform frame interval, ~30 Hz.
const WAVEFORM_TICK: Duration = Duration::from_millis(33);

/// Counts recordings. A worker that outlives its recording holds a stale
/// ticket: it stops, and anything it still produces is discarded.
#[derive(Clone, Default)]
pub struct Generation(Arc<AtomicU64>);

impl Generation {
    /// Start a recording; every earlier ticket becomes stale.
    pub fn begin(&self) -> Ticket {
        let id = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        Ticket {
            id,
            latest: Arc::clone(&self.0),
        }
    }
}

#[derive(Clone)]
pub struct Ticket {
    id: u64,
    latest: Arc<AtomicU64>,
}

impl Ticket {
    pub fn is_current(&self) -> bool {
        self.latest.load(Ordering::SeqCst) == self.id
    }
}

/// State the capture callback and the workers share with the recorder.
#[derive(Clone)]
pub struct Capture {
    pub generation: Generation,
    /// Set while the user is recording; the workers run until it drops.
    pub capturing: Arc<AtomicBool>,
    pub audio: Arc<Mutex<RecordingBuffer>>,
    pub sample_rate: Arc<Mutex<u32>>,
    pub waveform: Arc<WaveformMeter>,
    pub mic: Arc<MicStream>,
    /// Shared with the capture callback: drops samples while set.
    pub paused: Arc<AtomicBool>,
    /// Local-agreement decode state; created at start, taken by finalize.
    pub session: Arc<Mutex<Option<LocalAgreementSession>>>,
    /// The saved language when the recording started.
    pub language: Arc<Mutex<Option<String>>>,
    /// Transcript the native stream produced. `None` means finalize
    /// decodes the buffer itself.
    pub streamed: Arc<Mutex<Option<Streamed>>>,
    /// What the server made of the recording, when it decodes.
    pub answer: Arc<Mutex<Option<Answer>>>,
    /// The recording was thrown away, so nobody waits for its text.
    pub discarded: Arc<AtomicBool>,
    /// Signalled when the worker that streams the audio is done, so finalize
    /// does not read `streamed` or `answer` before its tail is in.
    pub stream_done: Arc<(Mutex<bool>, Condvar)>,
}

/// Start the workers of a recording that is decoded here, or `on_server`.
pub fn spawn_all(app: &AppHandle, capture: &Capture, ticket: &Ticket, on_server: bool) {
    *lock_recovering(&capture.stream_done.0) = false;
    spawn_waveform(app, capture.clone(), ticket.clone());
    if on_server {
        spawn_server_stream(app, capture.clone(), ticket.clone());
    } else {
        spawn_local_agreement(app, capture.clone(), ticket.clone());
        spawn_native_stream(app, capture.clone(), ticket.clone());
    }
}

/// The live preview a decode worker sends the pill, built only while shown.
/// The pill drops its text when the preview turns off, so any settings
/// change resends the current text, which a paused dictation won't change.
#[derive(Default)]
struct Preview {
    /// The settings revision the last poll saw.
    settings: Option<u64>,
}

impl Preview {
    /// Send the text if it `changed` or the settings did, skipping empty
    /// frames and any from a replaced recording.
    fn send(
        &mut self,
        app: &AppHandle,
        ticket: &Ticket,
        changed: bool,
        partial: impl FnOnce() -> (String, String),
    ) {
        let (pill, rev) = app.state::<Settings>().pill_at();
        let resend = self.settings.replace(rev) != Some(rev);
        if !pill.live_transcript || !(changed || resend) || !ticket.is_current() {
            return;
        }
        let (committed, tentative) = partial();
        if committed.is_empty() && tentative.is_empty() {
            return;
        }
        let _ = TranscriptionPartial {
            committed,
            tentative,
        }
        .emit_to(app, "pill");
    }
}

/// Signals on drop, so every early return unblocks finalize. A stale worker
/// stays silent; the flag belongs to the newer recording.
struct StreamDone {
    flag: Arc<(Mutex<bool>, Condvar)>,
    ticket: Ticket,
}

impl Drop for StreamDone {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.flag;
        let mut done = lock_recovering(lock);
        if self.ticket.is_current() {
            *done = true;
            cvar.notify_all();
        }
    }
}

/// Hand `feed` the recording as 16 kHz audio while it grows, until capture has
/// ended and all of it was fed. The flag marks the last call.
fn follow_recording(
    capture: &Capture,
    ticket: &Ticket,
    mut feed: impl FnMut(Result<Vec<f32>, String>, bool),
) {
    // Built on the first audio: the mic sets its rate when it opens.
    let mut converter: Option<To16k> = None;
    let mut taken = 0usize;
    loop {
        // Capture outlives `capturing` by the post-roll. Flags are read before
        // the buffer, so the pass that sees both off has everything.
        let last = !(capture.capturing.load(Ordering::SeqCst) || capture.mic.is_armed());
        let chunk = {
            let buf = lock_recovering(&capture.audio);
            // Under the lock `prepare` clears with, so `taken` stays in range.
            if !ticket.is_current() {
                return;
            }
            let chunk = buf.copy_from(taken);
            taken = buf.len();
            chunk
        };
        feed(convert(&mut converter, capture, &chunk, last), last);
        if last {
            return;
        }
        // Woken by the disarm, so the tail is fed without waiting out a poll.
        capture.mic.wait_while_armed(STREAM_POLL);
    }
}

fn convert(
    converter: &mut Option<To16k>,
    capture: &Capture,
    chunk: &[f32],
    last: bool,
) -> Result<Vec<f32>, String> {
    let converter = match converter {
        Some(converter) => converter,
        None if chunk.is_empty() => return Ok(Vec::new()),
        None => converter.insert(To16k::new(*lock_recovering(&capture.sample_rate))?),
    };
    let mut pcm = converter.push(chunk)?;
    if last {
        pcm.extend(converter.finish()?);
    }
    Ok(pcm)
}

/// Stream the recording to the server, which decodes it as it comes, and stash
/// its answer for finalize to collect.
fn spawn_server_stream(app: &AppHandle, capture: Capture, ticket: Ticket) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _done = StreamDone {
            flag: Arc::clone(&capture.stream_done),
            ticket: ticket.clone(),
        };
        let answer = stream_to_server(&app, &capture, &ticket);
        let mut stashed = lock_recovering(&capture.answer);
        if ticket.is_current() {
            *stashed = Some(answer);
        }
    });
}

fn stream_to_server(app: &AppHandle, capture: &Capture, ticket: &Ticket) -> Answer {
    let server = app.state::<Server>();
    let language = lock_recovering(&capture.language).clone();
    let mut dictation = server.start(language.as_deref(), true)?;
    let mut sent = Ok(());
    let mut text = (String::new(), String::new());
    let mut preview = Preview::default();
    follow_recording(capture, ticket, |pcm, _| {
        if sent.is_ok() {
            sent = pcm.and_then(|pcm| dictation.push(&pcm));
        }
        let newer = dictation.partial();
        let changed = newer.is_some();
        if let Some(newer) = newer {
            text = newer;
        }
        preview.send(app, ticket, changed, || text.clone());
    });
    if ticket.is_current() {
        let _ = TranscriptionPartialEnd.emit(app);
    }
    sent?;
    dictation.finish(|| capture.discarded.load(Ordering::SeqCst) || !ticket.is_current())
}

/// Feed captured audio into a streaming model's own session, stashing the
/// finished transcript for finalize to collect. The engine may still be
/// loading, so this worker and the local-agreement one both start, and each
/// exits once the loaded model turns out to be the other's.
fn spawn_native_stream(app: &AppHandle, capture: Capture, ticket: Ticket) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _done = StreamDone {
            flag: Arc::clone(&capture.stream_done),
            ticket: ticket.clone(),
        };
        let cache = app.state::<EngineCache>();

        let engine = loop {
            if !capture.capturing.load(Ordering::SeqCst) || !ticket.is_current() {
                return;
            }
            if let Some(engine) = cache.loaded() {
                break engine;
            }
            std::thread::sleep(STREAM_POLL);
        };

        if !engine.supports_streaming() {
            return;
        }
        // Marked before re-checking capture, which Cancel stops before the
        // engine: a cancel after the check still stops this stream.
        let mark = engine.cancel_mark();
        if !capture.capturing.load(Ordering::SeqCst) {
            return;
        }
        let language = lock_recovering(&capture.language).clone();
        let mut stream = match engine.stream(mark, language.as_deref()) {
            Ok(stream) => stream,
            Err(e) => {
                log::warn!("{e}");
                return;
            }
        };
        log::info!("decoding via streaming");

        // Long silence makes streaming models invent or drop words too.
        let mut gate = SilenceGate::default();
        let mut preview = Preview::default();
        follow_recording(&capture, &ticket, |pcm, last| {
            let changed = match pcm {
                Ok(pcm) => {
                    let mut speech = gate.push(&pcm);
                    if last {
                        speech.extend(gate.finish());
                    }
                    !speech.is_empty() && stream.feed(&speech)
                }
                Err(e) => {
                    stream.drop_chunk(&e);
                    false
                }
            };
            preview.send(&app, &ticket, changed, || stream.partial());
        });

        if ticket.is_current() {
            let _ = TranscriptionPartialEnd.emit(&app);
        }
        let finished = stream.finalize();
        let mut streamed = lock_recovering(&capture.streamed);
        if ticket.is_current() {
            *streamed = finished;
        }
    });
}

/// Feed the growing buffer to the `LocalAgreementSession` so finalize only has the
/// tail left to decode. Without a loaded engine, finalize decodes everything
/// in one pass. Ends the preview unless the native stream owns it.
fn spawn_local_agreement(app: &AppHandle, capture: Capture, ticket: Ticket) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache = app.state::<EngineCache>();
        let language = lock_recovering(&capture.language).clone();
        let mut route_logged = false;
        let mut native = false;
        let mut preview = Preview::default();
        while capture.capturing.load(Ordering::SeqCst) && ticket.is_current() {
            std::thread::sleep(STREAM_POLL);
            let Some(engine) = cache.loaded() else {
                continue;
            };
            if engine.supports_streaming() {
                native = true;
                break;
            }
            // As in the native stream: marked before capture is re-checked.
            let mark = engine.provisional_mark();

            // Lock order everywhere is session, then audio buffer. Finalize
            // takes the session first too, so it waits out an in-flight decode
            // and this worker exits on the emptied slot.
            let mut slot = lock_recovering(&capture.session);
            // Checked under the lock `prepare` takes to replace the session.
            if !ticket.is_current() || !capture.capturing.load(Ordering::SeqCst) {
                break;
            }
            let Some(session) = slot.as_mut() else {
                break;
            };
            let rate = *lock_recovering(&capture.sample_rate);
            let Some(new_audio) = ({
                let buf = lock_recovering(&capture.audio);
                session
                    .would_decode(buf.len(), rate)
                    .then(|| buf.copy_from(session.fed()))
            }) else {
                preview.send(&app, &ticket, false, || session.partial());
                continue;
            };

            if !route_logged {
                log::info!("decoding via local-agreement");
                route_logged = true;
            }

            session.poll(&new_audio, rate, &engine, mark, language.as_deref());
            preview.send(&app, &ticket, true, || session.partial());
        }
        if !native && ticket.is_current() {
            let _ = TranscriptionPartialEnd.emit(&app);
        }
    });
}

/// Emit waveform levels while recording, and flat ones once at a pause. The
/// same tick warns once if the mic dies, so the user stops talking into it.
fn spawn_waveform(app: &AppHandle, capture: Capture, ticket: Ticket) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(WAVEFORM_TICK);
        let mut warned = false;
        let mut flat = false;
        while capture.capturing.load(Ordering::SeqCst) && ticket.is_current() {
            tick.tick().await;
            let paused = capture.paused.load(Ordering::SeqCst);
            if !(paused && flat) {
                let levels = if paused {
                    [0.0; BANDS]
                } else {
                    capture.waveform.levels()
                };
                let _ = PillWaveform(levels).emit_to(&app, "pill");
                flat = paused;
            }
            if !warned && capture.mic.is_dead() {
                warned = true;
                let _ = TranscriptionWarning(
                    "Your microphone stopped. Stop recording to keep what was captured."
                        .to_string(),
                )
                .emit(&app);
            }
        }
        if ticket.is_current() {
            let _ = PillWaveform([0.0; BANDS]).emit_to(&app, "pill");
        }
    });
}

#[cfg(test)]
#[path = "../../tests/unit/session/workers.rs"]
mod tests;
