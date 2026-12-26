//! A History entry as the frontend receives it.

use serde::Serialize;

use super::Recordings;
use crate::data::rows::transcript::Transcript;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptResponse {
    pub id: i64,
    pub content: String,
    pub word_count: i64,
    pub duration_seconds: Option<f64>,
    /// App the transcript was dictated into; `None` when it wasn't determined.
    pub target_app: Option<String>,
    pub created_at: String,
    /// Kept past the saved-audio limit.
    pub pinned: bool,
    /// Where the saved audio is, when the entry has some.
    pub audio_path: Option<String>,
    /// File name of the imported audio, for entries that were not dictated.
    pub source_name: Option<String>,
    /// Catalog id of the model that produced the text.
    pub model: Option<String>,
    /// An import whose text is still being transcribed.
    pub pending: bool,
    /// Changes with every rewrite of the text; Undo names the one it undoes.
    pub revision: i64,
}

impl TranscriptResponse {
    pub fn new(value: Transcript, recordings: &Recordings) -> Self {
        Self {
            id: value.id,
            content: value.content,
            word_count: value.word_count,
            duration_seconds: value.duration_seconds,
            target_app: value.target_app,
            created_at: value.created_at.to_string(),
            pinned: value.pinned,
            audio_path: value
                .has_audio
                .then(|| recordings.path(value.id).to_string_lossy().into_owned()),
            source_name: value.source_name,
            model: value.model,
            pending: value.pending,
            revision: value.revision,
        }
    }
}
