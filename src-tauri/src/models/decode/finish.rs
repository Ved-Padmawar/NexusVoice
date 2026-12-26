//! The end of a recording: its transcript from whichever decode path ran, with
//! one more try over the whole audio when that path failed.

use crate::models::{Hints, TranscriptionEngine};

use super::live::Live;
use super::local_agreement::{self, contains_speech, FinalText, LocalAgreementSession};
use super::streaming::Streamed;

pub const AUDIO_FAILED: &str = "Couldn't process the recorded audio. Please try again.";

/// A finished recording's transcript, before cleanup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub text: String,
    /// `false` when the end of the recording may be missing.
    pub complete: bool,
    /// Voice detection found speech that no words came from.
    pub heard_speech: bool,
    /// The transcript's language, if known.
    pub language: Option<String>,
    /// The model was listening for the vocabulary.
    pub hinted: bool,
}

/// Turn a recording into its transcript, from what was decoded `live` plus the
/// audio that had not reached. Errors are fit to show.
pub fn finish(
    engine: &TranscriptionEngine,
    live: Live,
    samples: &[f32],
    sample_rate: u32,
    hints: &Hints,
) -> Result<Outcome, &'static str> {
    let run_buffer = |session| decode_buffer(engine, session, samples, sample_rate, hints);
    let hinted = !matches!(live, Live::Streamed(_)) && engine.supports_vocabulary();
    let first = match live {
        Live::Streamed(Streamed { text, truncated }) => Ok(FinalText {
            text,
            complete: !truncated,
        }),
        Live::Agreed(session) => run_buffer(Some(*session)),
        Live::Nothing => run_buffer(None),
    };
    let speech = || contains_speech(samples, sample_rate);
    let FinalText { text, complete } = or_retry(first, speech, || run_buffer(None))?;
    Ok(Outcome {
        // Judged before cleanup, which empties a dictation of only "um".
        heard_speech: !has_words(&text) && speech(),
        text,
        complete,
        language: engine.output_language(hints),
        hinted,
    })
}

/// `first`, unless it failed: then the whole recording is decoded `again`,
/// once, from memory. It failed when it lost audio, or found no words in
/// `speech`. A retry that does no better never costs the text already there.
fn or_retry(
    first: Result<FinalText, &'static str>,
    speech: impl Fn() -> bool,
    again: impl FnOnce() -> Result<FinalText, &'static str>,
) -> Result<FinalText, &'static str> {
    let failed = first
        .as_ref()
        .map_or(true, |f| !f.complete || (!has_words(&f.text) && speech()));
    if !failed {
        return first;
    }
    log::warn!("the transcription failed; decoding the whole recording once more");
    match (first, again()) {
        (Ok(first), Ok(retry)) if has_words(&retry.text) => {
            Ok(if retry.complete || !has_words(&first.text) {
                retry
            } else {
                first
            })
        }
        (Ok(first), _) => Ok(first),
        (Err(_), retry) => retry,
    }
}

fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

fn decode_buffer(
    engine: &TranscriptionEngine,
    session: Option<LocalAgreementSession>,
    samples: &[f32],
    sample_rate: u32,
    hints: &Hints,
) -> Result<FinalText, &'static str> {
    local_agreement::finalize(session, samples, sample_rate, engine, hints).map_err(|e| {
        log::error!("finalize failed: {e}");
        AUDIO_FAILED
    })
}

#[cfg(test)]
#[path = "../../../tests/unit/models/decode/finish.rs"]
mod tests;
