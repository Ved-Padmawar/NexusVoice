//! What a dictation tells the windows while it runs and when it ends.

use serde::Serialize;
use specta::Type;
use tauri_specta::Event;

use crate::audio::waveform::BANDS;

/// The words so far, sent only while the pill shows them. Both decode paths
/// produce the same split, so the pill never needs to know which one ran.
#[derive(Debug, Clone, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionPartial {
    pub committed: String,
    pub tentative: String,
}

#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct TranscriptionPartialEnd;

/// A recording finished. Saving and pasting are reported separately: a failed
/// paste leaves the transcript in history, a failed save still pastes.
#[derive(Debug, Clone, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionComplete {
    /// Why the transcript could not be pasted; `None` when it was, or when
    /// there was nothing to paste.
    pub paste_error: Option<String>,
    /// The transcript is in history. A failed paste may only point there
    /// when this is set.
    pub saved: bool,
}

/// A recording produced no transcript. The message is for the user.
#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct TranscriptionError(pub String);

/// Something the user should know about while the recording carries on.
#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct TranscriptionWarning(pub String);

/// Spellings the dictionary took from the user's edits to a pasted transcript.
#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct WordsLearned(pub Vec<String>);

/// Capture levels for the pill waveform, one per band, 0–1.
#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct PillWaveform(pub [f32; BANDS]);
