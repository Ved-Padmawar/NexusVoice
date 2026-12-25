//! One dictation: its audio as it arrives, and the decode that keeps up with
//! it, so little is left to do when the user stops talking.

use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use crate::models::decode::{finish, LocalAgreementSession, Outcome, Streamed};
use crate::models::vad::SilenceGate;
use crate::models::TranscriptionEngine;
use crate::protocol::SAMPLE_RATE;
use crate::sync::lock_recovering;
use opusic_c::{Channels, Decoder, SampleRate};
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use crate::library::Library;

/// The longest an Opus packet may be: 120 ms.
const MAX_PACKET_SAMPLES: usize = SAMPLE_RATE as usize * 120 / 1000;
/// Two hours, ~460 MB held in memory.
const MAX_SAMPLES: usize = SAMPLE_RATE as usize * 2 * 60 * 60;
/// New audio a decoder waits for, 100 ms: each feed is a round trip to the
/// engine's worker, so packets are not fed one by one.
const MIN_FEED: usize = SAMPLE_RATE as usize / 10;

/// How long a cancelled decode may run on. Stopping it costs a model reload, so
/// a short one is left to end by itself.
const CANCEL_GRACE: Duration = Duration::from_secs(5);

/// Turns a dictation's Opus packets into samples on its [`Audio`].
pub struct Microphone {
    opus: Decoder,
    packet: Vec<f32>,
    audio: Arc<Audio>,
}

impl Microphone {
    pub fn new(audio: Arc<Audio>) -> Result<Self, String> {
        Ok(Self {
            opus: Decoder::new(Channels::Mono, SampleRate::Hz16000)
                .map_err(|e| format!("Opus decoder unavailable: {e:?}"))?,
            packet: vec![0.0; MAX_PACKET_SAMPLES],
            audio,
        })
    }

    pub fn push(&mut self, packet: &[u8]) -> Result<(), String> {
        // To libopus an empty packet means a lost one, which TCP never has.
        if packet.is_empty() {
            return Err("An audio packet was empty.".to_string());
        }
        let decoded = self
            .opus
            .decode_float_to_slice(packet, &mut self.packet, false)
            .map_err(|e| format!("An audio packet could not be decoded ({e:?})."))?;
        self.audio.push(&self.packet[..decoded])
    }
}

#[derive(Default)]
struct Heard {
    samples: Vec<f32>,
    ended: bool,
}

/// A dictation's audio, filled by the connection and read by the decoder.
#[derive(Default)]
pub struct Audio {
    heard: Mutex<Heard>,
    changed: Condvar,
    cancelled: CancellationToken,
    /// Set once the decoder has the engine, for [`Self::finish`] to interrupt.
    engine: OnceLock<Arc<TranscriptionEngine>>,
}

impl Audio {
    fn push(&self, samples: &[f32]) -> Result<(), String> {
        let mut heard = lock_recovering(&self.heard);
        if heard.samples.len() + samples.len() > MAX_SAMPLES {
            return Err("The dictation is too long.".to_string());
        }
        heard.samples.extend_from_slice(samples);
        self.changed.notify_one();
        Ok(())
    }

    /// All audio is in.
    pub fn finish(&self) {
        lock_recovering(&self.heard).ended = true;
        self.changed.notify_one();
        // A pass over unfinished audio is worth nothing now.
        if let Some(engine) = self.engine.get() {
            engine.interrupt();
        }
    }

    /// Give up on the dictation, also after [`Self::finish`].
    pub fn cancel(&self) {
        self.cancelled.cancel();
        self.finish();
    }

    /// Wait until `ready` accepts the number of samples heard, or the audio
    /// ends. Returns the samples after `from`, and whether it ended.
    fn next(&self, from: usize, ready: impl Fn(usize) -> bool) -> (Vec<f32>, bool) {
        let heard = self
            .changed
            .wait_while(lock_recovering(&self.heard), |heard| {
                !heard.ended && !ready(heard.samples.len())
            })
            .unwrap_or_else(PoisonError::into_inner);
        (heard.samples[from..].to_vec(), heard.ended)
    }

    fn take(&self) -> Vec<f32> {
        std::mem::take(&mut lock_recovering(&self.heard).samples)
    }
}

/// Transcribe a dictation while it is spoken, once the engine is free. `None`
/// if it was cancelled; errors are fit to show. `on_partial` gets the text
/// whenever it changes, as settled and still-open parts.
pub async fn transcribe(
    library: &Library,
    audio: Arc<Audio>,
    language: Option<String>,
    on_partial: impl FnMut((String, String)) + Send + 'static,
) -> Option<Result<Outcome, &'static str>> {
    // Held to the end, so stopping the engine below can't hit the next dictation.
    let turn = library.engine_turn().await;
    let Some(engine) = turn.as_ref() else {
        return Some(Err("No model is loaded on the server."));
    };
    let (worker, heard) = (Arc::clone(engine), Arc::clone(&audio));
    let mut decoding =
        spawn_blocking(move || decode(&worker, &heard, language.as_deref(), on_partial));
    let overdue = async {
        audio.cancelled.cancelled().await;
        sleep(CANCEL_GRACE).await;
    };
    let decoded = tokio::select! {
        decoded = &mut decoding => decoded,
        () = overdue => {
            engine.cancel();
            decoding.await
        }
    };
    library.refresh_backend(engine);
    decoded.unwrap_or_else(|e| {
        log::error!("dictation task died: {e}");
        Some(Err("Transcription failed unexpectedly. Please try again."))
    })
}

/// See [`transcribe`]. Blocks until the audio ends.
fn decode(
    engine: &Arc<TranscriptionEngine>,
    audio: &Audio,
    language: Option<&str>,
    on_partial: impl FnMut((String, String)),
) -> Option<Result<Outcome, &'static str>> {
    let _ = audio.engine.set(Arc::clone(engine));
    let (session, streamed) = if engine.supports_streaming() {
        (None, stream(engine, audio, language, on_partial))
    } else {
        (Some(agree(engine, audio, language, on_partial)), None)
    };
    // The audio has ended, so nothing is added after this.
    if audio.cancelled.is_cancelled() {
        return None;
    }
    let samples = audio.take();
    let outcome = finish(engine, session, streamed, &samples, SAMPLE_RATE, language);
    (!audio.cancelled.is_cancelled()).then_some(outcome)
}

/// Feed a streaming model's own session. `None` when it lost audio, so the
/// recording must be decoded again.
fn stream(
    engine: &TranscriptionEngine,
    audio: &Audio,
    language: Option<&str>,
    mut on_partial: impl FnMut((String, String)),
) -> Option<Streamed> {
    let mut stream = match engine.stream(engine.cancel_mark(), language) {
        Ok(stream) => stream,
        Err(e) => {
            log::warn!("{e}");
            audio.next(0, |_| false);
            return None;
        }
    };
    // Long silence makes streaming models invent or drop words.
    let mut gate = SilenceGate::default();
    let mut fed = 0;
    loop {
        let (chunk, ended) = audio.next(fed, |len| len >= fed + MIN_FEED);
        if audio.cancelled.is_cancelled() {
            return None;
        }
        fed += chunk.len();
        let mut speech = gate.push(&chunk);
        if ended {
            speech.extend(gate.finish());
        }
        if !speech.is_empty() && stream.feed(&speech) {
            on_partial(stream.partial());
        }
        if ended {
            return stream.finalize();
        }
    }
}

/// Re-decode a single-shot model's growing window until the audio ends.
fn agree(
    engine: &TranscriptionEngine,
    audio: &Audio,
    language: Option<&str>,
    mut on_partial: impl FnMut((String, String)),
) -> LocalAgreementSession {
    let mut session = LocalAgreementSession::new();
    let mut shown = (String::new(), String::new());
    let mut seen = 0;
    loop {
        // Before the end is checked: one that comes later makes the mark stale.
        let mark = engine.provisional_mark();
        let (chunk, ended) = audio.next(session.fed(), |len| {
            len >= seen + MIN_FEED && session.would_decode(len, SAMPLE_RATE)
        });
        if ended {
            return session;
        }
        seen = session.fed() + chunk.len();
        session.poll(&chunk, SAMPLE_RATE, engine, mark, language);
        let partial = session.partial();
        if partial != shown {
            shown.clone_from(&partial);
            on_partial(partial);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/dictation.rs"]
mod tests;
