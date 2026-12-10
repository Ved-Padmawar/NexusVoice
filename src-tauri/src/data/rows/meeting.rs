use chrono::NaiveDateTime;
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type, sqlx::Type)]
#[serde(rename_all = "camelCase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum MeetingSource {
    Live,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type, sqlx::Type)]
#[serde(rename_all = "camelCase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum MeetingStatus {
    /// Being recorded, or interrupted while it was.
    Recording,
    Queued,
    Processing,
    Done,
    Failed,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Meeting {
    pub id: i64,
    pub title: String,
    pub created_at: NaiveDateTime,
    pub duration_ms: i64,
    pub source: MeetingSource,
    pub status: MeetingStatus,
    pub audio_file: Option<String>,
    pub summary: Option<String>,
    pub error: Option<String>,
}

/// A meeting as the list shows it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MeetingListed {
    pub id: i64,
    pub title: String,
    pub created_at: NaiveDateTime,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    /// Whether processing found any speech.
    pub has_transcript: bool,
    pub has_audio: bool,
}

/// One line of a meeting: what one speaker said, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSegment {
    /// 1-based, in order of first appearance.
    pub speaker: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// The name given to one of a meeting's speakers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerName {
    pub speaker: i64,
    pub name: String,
}
