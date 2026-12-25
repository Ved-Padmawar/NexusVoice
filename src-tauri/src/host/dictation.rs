//! One dictation from another device: its audio as it arrives, and the decode
//! that keeps up with it, so little is left when its user stops talking.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use opusic_c::{Channels, Decoder, SampleRate};

use crate::models::decode::{finish, LocalAgreementSession, Outcome, StreamSession, Streamed};
use crate::models::vad::SilenceGate;
use crate::models::TranscriptionEngine;
use crate::server::protocol::SAMPLE_RATE;
use crate::sync::lock_recovering;

/// The longest an Opus packet may be: 120 ms.
const MAX_PACKET_SAMPLES: usize = SAMPLE_RATE as usize * 120 / 1000;
/// Two hours, ~460 MB held in memory.
const MAX_SAMPLES: usize = SAMPLE_RATE as usize * 2 * 60 * 60;
/// New audio a decoder waits for, 100 ms: each feed is a round trip to the
/// engine's worker, so packets are not fed one by one.
const MIN_FEED: usize = SAMPLE_RATE as usize / 10;
/// How often a decoder waiting for audio checks whether to give way.
const YIELD_POLL: Duration = Duration::from_millis(100);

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
    ended: Option<Instant>,
}

/// A dictation's audio, filled by the connection and read by the decoder.
#[derive(Default)]
pub struct Audio {
    /// Spoken as it arrives, not already recorded.
    live: bool,
    heard: Mutex<Heard>,
    changed: Condvar,
    cancelled: AtomicBool,
}

impl Audio {
    pub fn new(live: bool) -> Self {
        Self {
            live,
            ..Self::default()
        }
    }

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
        lock_recovering(&self.heard)
            .ended
            .get_or_insert_with(Instant::now);
        self.changed.notify_one();
    }

    /// Give up on the dictation, also after [`Self::finish`].
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.finish();
    }

    /// Whether more of it is being spoken.
    fn is_live(&self) -> bool {
        self.live && lock_recovering(&self.heard).ended.is_none()
    }

    /// How long it is so far.
    pub fn duration(&self) -> Duration {
        let samples = lock_recovering(&self.heard).samples.len();
        Duration::from_secs(samples as u64) / SAMPLE_RATE
    }

    pub fn since_end(&self) -> Duration {
        lock_recovering(&self.heard)
            .ended
            .map_or(Duration::ZERO, |ended| ended.elapsed())
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Wait until `ready` accepts the number of samples heard, or the audio
    /// ends. Returns the samples after `from` and whether it ended, or `None`
    /// to `give_way`.
    pub fn next(
        &self,
        from: usize,
        ready: impl Fn(usize) -> bool,
        give_way: impl Fn() -> bool,
    ) -> Option<(Vec<f32>, bool)> {
        let mut heard = lock_recovering(&self.heard);
        while heard.ended.is_none() && !ready(heard.samples.len()) {
            if give_way() {
                return None;
            }
            heard = self
                .changed
                .wait_timeout(heard, YIELD_POLL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        (!give_way()).then(|| (heard.samples[from..].to_vec(), heard.ended.is_some()))
    }
}

/// Transcribe a dictation, a live one while it is spoken; blocks until its
/// audio ends.
/// `None` when it was told to `give_way` first. `on_partial` gets the text
/// whenever it changes, as settled and still-open parts.
pub fn decode(
    engine: &TranscriptionEngine,
    audio: &Audio,
    language: Option<&str>,
    give_way: &impl Fn() -> bool,
    on_partial: &mut impl FnMut(String, String),
) -> Option<Result<Outcome, &'static str>> {
    let (session, streamed) = if !audio.is_live() {
        // Nothing to keep up with, also when a dictation had to wait for the
        // engine: one pass over all of it is many times faster.
        (None, None)
    } else if engine.supports_streaming() {
        (None, stream(engine, audio, language, give_way, on_partial)?)
    } else {
        let session = agree(engine, audio, language, give_way, on_partial)?;
        (Some(session), None)
    };
    let (samples, _) = audio.next(0, |_| false, give_way)?;
    Some(finish(
        engine,
        session,
        streamed,
        &samples,
        SAMPLE_RATE,
        language,
    ))
}

/// Feed a streaming model's own session. `Some(None)` when it lost audio, so
/// the recording must be decoded again.
#[allow(clippy::option_option)] // giving way and losing audio are different ends
fn stream(
    engine: &TranscriptionEngine,
    audio: &Audio,
    language: Option<&str>,
    give_way: &impl Fn() -> bool,
    on_partial: &mut impl FnMut(String, String),
) -> Option<Option<Streamed>> {
    let mut stream: StreamSession = match engine.stream(engine.cancel_mark(), language) {
        Ok(stream) => stream,
        Err(e) => {
            log::warn!("{e}");
            return Some(None);
        }
    };
    // Long silence makes streaming models invent or drop words.
    let mut gate = SilenceGate::default();
    let mut fed = 0;
    loop {
        let (chunk, ended) = audio.next(fed, |len| len >= fed + MIN_FEED, give_way)?;
        fed += chunk.len();
        let mut speech = gate.push(&chunk);
        if ended {
            speech.extend(gate.finish());
        }
        if !speech.is_empty() && stream.feed(&speech) {
            let (committed, tentative) = stream.partial();
            on_partial(committed, tentative);
        }
        if ended {
            return Some(stream.finalize());
        }
    }
}

/// Re-decode a single-shot model's growing window until the audio ends.
fn agree(
    engine: &TranscriptionEngine,
    audio: &Audio,
    language: Option<&str>,
    give_way: &impl Fn() -> bool,
    on_partial: &mut impl FnMut(String, String),
) -> Option<LocalAgreementSession> {
    let mut session = LocalAgreementSession::new();
    let mut shown = (String::new(), String::new());
    let mut seen = 0;
    loop {
        let (chunk, ended) = audio.next(
            session.fed(),
            |len| len >= seen + MIN_FEED && session.would_decode(len, SAMPLE_RATE),
            give_way,
        )?;
        if ended {
            return Some(session);
        }
        seen = session.fed() + chunk.len();
        let mark = engine.provisional_mark();
        session.poll(&chunk, SAMPLE_RATE, engine, mark, language);
        let partial = session.partial();
        if partial != shown {
            shown.clone_from(&partial);
            on_partial(partial.0, partial.1);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/host/dictation.rs"]
mod tests;
