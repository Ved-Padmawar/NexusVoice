//! Background work for the recording in progress: the waveform feed and the
//! decode that runs while the user speaks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::audio::{waveform::BANDS, MicStream};
use crate::models::cache::EngineCache;
use crate::models::decode::{decode_live, follow_16k, Live, LiveAudio, Next, Text};
use crate::models::Hints;
use crate::server::dictation::Answer;
use crate::server::Server;
use crate::settings::Settings;

use super::events::{
    PillWaveform, TranscriptionPartial, TranscriptionPartialEnd, TranscriptionWarning,
};

/// How often the decode looks for audio, and at the preview's settings.
const STREAM_POLL: Duration = Duration::from_millis(200);

/// Waveform frame interval, ~30 Hz.
const WAVEFORM_TICK: Duration = Duration::from_millis(33);

/// One recording, as its workers see it. The recorder waits for the decode
/// before the next one starts, so the microphone's audio is always this one's.
pub struct Take {
    mic: Arc<MicStream>,
    pub hints: Hints,
    /// Until the user stops; the microphone goes on for its post-roll.
    capturing: AtomicBool,
    /// Thrown away, so nobody waits for its text.
    discarded: AtomicBool,
}

impl Take {
    pub fn new(mic: Arc<MicStream>, hints: Hints) -> Self {
        Self {
            mic,
            hints,
            capturing: AtomicBool::new(true),
            discarded: AtomicBool::new(false),
        }
    }

    pub fn stop(&self) {
        self.capturing.store(false, Ordering::SeqCst);
    }

    pub fn discard(&self) {
        self.discarded.store(true, Ordering::SeqCst);
        self.stop();
    }
}

impl LiveAudio for Take {
    fn sample_rate(&self) -> u32 {
        self.mic.sample_rate()
    }

    fn is_live(&self) -> bool {
        self.capturing.load(Ordering::SeqCst)
    }

    fn next(&self, from: usize, ready: &dyn Fn(usize) -> bool) -> Next {
        let mut waited = false;
        loop {
            // Read before the buffer, so the look that sees both off has
            // everything.
            let ended = !(self.is_live() || self.mic.is_armed());
            let chunk = self
                .mic
                .read(|audio| (ended || ready(audio.len())).then(|| audio.copy_from(from)));
            match chunk {
                Some(chunk) if ended => return Next::Ended(chunk),
                Some(chunk) => return Next::Audio(chunk),
                None if waited => return Next::Nothing,
                None => {}
            }
            // Woken by the disarm, so the tail doesn't wait out a poll.
            self.mic.wait_while_armed(STREAM_POLL);
            waited = true;
        }
    }
}

/// The live preview the decode sends the pill, while it is shown. The pill
/// drops its text when the preview turns off, so any settings change resends
/// the current text, which a paused dictation won't change.
#[derive(Default)]
struct Preview {
    settings: Option<u64>,
}

impl Preview {
    fn send(&mut self, app: &AppHandle, changed: bool, (committed, tentative): &Text) {
        let (pill, rev) = app.state::<Settings>().pill_at();
        let resend = self.settings.replace(rev) != Some(rev);
        let empty = committed.is_empty() && tentative.is_empty();
        if !pill.live_transcript || !(changed || resend) || empty {
            return;
        }
        let _ = TranscriptionPartial {
            committed: committed.clone(),
            tentative: tentative.clone(),
        }
        .emit_to(app, "pill");
    }
}

/// Run the decode of a recording off the runtime, and end its preview.
fn spawn_decode<T: Send + 'static>(
    app: &AppHandle,
    take: &Arc<Take>,
    decode: impl FnOnce(&AppHandle, &Take) -> T + Send + 'static,
) -> JoinHandle<T> {
    let (app, take) = (app.clone(), Arc::clone(take));
    tauri::async_runtime::spawn_blocking(move || {
        let decoded = decode(&app, &take);
        let _ = TranscriptionPartialEnd.emit(&app);
        decoded
    })
}

pub fn spawn_on_server(app: &AppHandle, take: &Arc<Take>) -> JoinHandle<Answer> {
    spawn_decode(app, take, |app, take| {
        let server = app.state::<Server>();
        let mut dictation = server.start(&take.hints, true)?;
        let mut sent = Ok(());
        let mut text = Text::default();
        let mut preview = Preview::default();
        follow_16k(take, |pcm, _| {
            if sent.is_ok() {
                sent = pcm.and_then(|pcm| dictation.push(&pcm));
            }
            let newer = dictation.partial();
            let changed = newer.is_some();
            text = newer.unwrap_or_else(|| std::mem::take(&mut text));
            preview.send(app, changed, &text);
        });
        sent?;
        dictation.finish(|| take.discarded.load(Ordering::SeqCst))
    })
}

/// Decode the recording here as it comes, once the engine is loaded.
pub fn spawn_here(app: &AppHandle, take: &Arc<Take>) -> JoinHandle<Live> {
    spawn_decode(app, take, |app, take| {
        let cache = app.state::<EngineCache>();
        let engine = loop {
            if !take.is_live() {
                return Live::Nothing;
            }
            if let Some(engine) = cache.loaded() {
                break engine;
            }
            take.mic.wait_while_armed(STREAM_POLL);
        };
        let mut preview = Preview::default();
        decode_live(&engine, take, &take.hints, &mut |changed, text| {
            preview.send(app, changed, text);
        })
        .unwrap_or_default()
    })
}

/// Emit waveform levels while recording, and flat ones once at a pause. The
/// same tick warns once if the mic dies, so the user stops talking into it.
pub fn spawn_waveform(app: &AppHandle, take: &Arc<Take>) {
    let (app, take) = (app.clone(), Arc::clone(take));
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(WAVEFORM_TICK);
        let mut warned = false;
        let mut flat = false;
        while take.is_live() {
            tick.tick().await;
            let paused = take.mic.is_paused();
            if !(paused && flat) {
                let levels = if paused {
                    [0.0; BANDS]
                } else {
                    take.mic.levels()
                };
                let _ = PillWaveform(levels).emit_to(&app, "pill");
                flat = paused;
            }
            if !warned && take.mic.is_dead() {
                warned = true;
                let _ = TranscriptionWarning(
                    "Your microphone stopped. Stop recording to keep what was captured."
                        .to_string(),
                )
                .emit(&app);
            }
        }
        let _ = PillWaveform([0.0; BANDS]).emit_to(&app, "pill");
    });
}
