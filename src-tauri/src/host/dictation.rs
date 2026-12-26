//! One dictation from another device: its audio as it arrives, and the decode
//! that keeps up with it, so little is left when its user stops talking.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use opusic_c::{Channels, Decoder, SampleRate};

use crate::models::decode::{decode_live, finish, LiveAudio, Next, Outcome};
use crate::models::{Hints, TranscriptionEngine};
use crate::server::protocol::SAMPLE_RATE;
use crate::sync::lock_recovering;

/// The longest an Opus packet may be: 120 ms.
const MAX_PACKET_SAMPLES: usize = SAMPLE_RATE as usize * 120 / 1000;
/// Two hours, ~460 MB held in memory.
const MAX_SAMPLES: usize = SAMPLE_RATE as usize * 2 * 60 * 60;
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
}

struct Listening<'a, F> {
    audio: &'a Audio,
    /// Whether this PC needs the engine for itself.
    interrupted: &'a F,
}

impl<F: Fn() -> bool> Listening<'_, F> {
    /// All of it, once it ended; `None` when it gave way.
    fn whole(&self) -> Option<Vec<f32>> {
        loop {
            match self.next(0, &|_| false) {
                Next::Ended(samples) => return Some(samples),
                Next::GiveWay => return None,
                Next::Audio(_) | Next::Nothing => {}
            }
        }
    }
}

impl<F: Fn() -> bool> LiveAudio for Listening<'_, F> {
    fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }

    fn is_live(&self) -> bool {
        self.audio.live && lock_recovering(&self.audio.heard).ended.is_none()
    }

    fn next(&self, from: usize, ready: &dyn Fn(usize) -> bool) -> Next {
        let heard = lock_recovering(&self.audio.heard);
        let (heard, _) = self
            .audio
            .changed
            .wait_timeout_while(heard, YIELD_POLL, |heard| {
                heard.ended.is_none() && !ready(heard.samples.len())
            })
            .unwrap_or_else(PoisonError::into_inner);
        if self.audio.cancelled() || (self.interrupted)() {
            Next::GiveWay
        } else if heard.ended.is_some() {
            Next::Ended(heard.samples[from..].to_vec())
        } else if ready(heard.samples.len()) {
            Next::Audio(heard.samples[from..].to_vec())
        } else {
            Next::Nothing
        }
    }
}

/// Transcribe a dictation, a live one while it is spoken; blocks until its
/// audio ends. `None` when it was cancelled or `interrupted`. `on_partial`
/// gets the text whenever it changes, as settled and still-open parts.
pub fn decode(
    engine: &TranscriptionEngine,
    audio: &Audio,
    hints: &Hints,
    interrupted: &impl Fn() -> bool,
    on_partial: &mut impl FnMut(String, String),
) -> Option<Result<Outcome, &'static str>> {
    let listening = Listening { audio, interrupted };
    // Nothing to keep up with once it ended, also when it had to wait for the
    // engine: one pass over all of it is many times faster.
    let live = decode_live(engine, &listening, hints, &mut |changed, text| {
        if changed {
            on_partial(text.0.clone(), text.1.clone());
        }
    })?;
    let samples = listening.whole()?;
    Some(finish(engine, live, &samples, SAMPLE_RATE, hints))
}

#[cfg(test)]
#[path = "../../tests/unit/host/dictation.rs"]
mod tests;
