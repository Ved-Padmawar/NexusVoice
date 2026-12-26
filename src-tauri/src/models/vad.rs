//! Voice activity from earshot: which 16 ms frames of 16 kHz audio hold speech.

use std::collections::VecDeque;

/// earshot requires exactly 256 samples (16 ms) per frame.
pub const FRAME: usize = 256;
/// Mic hiss with no one speaking scores up to ~0.67; quiet speech ~0.8+.
pub const SPEECH_ENTER: f32 = 0.7;
/// Silence kept before speech: earshot scores a word's soft onset late, and
/// Parakeet garbles or drops words when the audio opens right on one.
pub const KEEP_BEFORE: usize = 19; // ~300 ms
/// Silence kept after speech: a word's fading end scores low too.
const KEEP_AFTER: usize = 28; // ~450 ms

/// Whether each whole frame holds speech. A trailing partial frame is left out.
pub fn speech_frames(samples_16k: &[f32]) -> Vec<bool> {
    let mut vad = earshot::Detector::default_boxed();
    samples_16k
        .as_chunks::<FRAME>()
        .0
        .iter()
        .map(|frame| vad.predict(frame.as_slice()).as_f32() >= SPEECH_ENTER)
        .collect()
}

/// The audio with every pause cut down to its edges, empty when nothing in it
/// is speech. Decoders invent words in long silence and gain nothing from it.
pub fn compact_silence(samples_16k: &[f32]) -> Vec<f32> {
    let mut gate = SilenceGate::default();
    let mut out = gate.push(samples_16k);
    out.extend(gate.finish());
    out
}

/// [`compact_silence`] for audio that arrives in pieces: each piece gives back
/// what is known to be kept, so a frame waits at most until the next speech.
pub struct SilenceGate {
    detector: Box<earshot::Detector>,
    /// Samples short of a whole frame, carried into the next push.
    partial: Vec<f32>,
    /// Silent frames since the hangover ran out; the last few are emitted if
    /// speech follows.
    held: VecDeque<[f32; FRAME]>,
    /// Frames still kept after the last speech.
    hangover: usize,
    last_kept: bool,
}

impl Default for SilenceGate {
    fn default() -> Self {
        Self {
            detector: earshot::Detector::default_boxed(),
            partial: Vec::new(),
            held: VecDeque::with_capacity(KEEP_BEFORE + 1),
            hangover: 0,
            last_kept: false,
        }
    }
}

impl SilenceGate {
    pub fn push(&mut self, samples_16k: &[f32]) -> Vec<f32> {
        self.partial.extend_from_slice(samples_16k);
        let (frames, rest) = self.partial.as_chunks::<FRAME>();
        let mut out = Vec::with_capacity(self.partial.len());
        for frame in frames {
            if self.detector.predict(frame.as_slice()).as_f32() >= SPEECH_ENTER {
                out.extend(self.held.drain(..).flatten());
                out.extend_from_slice(frame);
                self.hangover = KEEP_AFTER;
                self.last_kept = true;
            } else if self.hangover > 0 {
                out.extend_from_slice(frame);
                self.hangover -= 1;
                self.last_kept = true;
            } else {
                self.held.push_back(*frame);
                if self.held.len() > KEEP_BEFORE {
                    self.held.pop_front();
                }
                self.last_kept = false;
            }
        }
        self.partial = rest.to_vec();
        out
    }

    /// The final partial frame, kept only if the frame before it was.
    pub fn finish(&mut self) -> Vec<f32> {
        let rest = std::mem::take(&mut self.partial);
        if self.last_kept {
            rest
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/models/vad.rs"]
pub(crate) mod tests;
