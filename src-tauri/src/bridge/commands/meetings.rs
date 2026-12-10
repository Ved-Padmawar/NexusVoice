//! Meetings: recording or importing one, its processing, and reading and
//! editing what it produced.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::data::export::write_new;
use crate::data::repositories::meeting::MeetingRepository;
use crate::data::rows::meeting::{MeetingSegment, MeetingSource, MeetingStatus, SpeakerName};
use crate::data::Database;
use crate::meetings::export::{self as notes, MeetingExportFormat, Notes};
use crate::meetings::{self, Meetings};

use super::error::ApiError;

/// The longest title a meeting takes.
const TITLE_CHARS: usize = 200;
/// The longest name a speaker takes.
const NAME_CHARS: usize = 60;

/// A meeting as the list shows it.
#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MeetingListItem {
    pub id: i64,
    pub title: String,
    pub created_at: String,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub has_transcript: bool,
    /// Whether its audio was kept.
    pub has_audio: bool,
}

/// A meeting with everything it produced.
#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetail {
    pub id: i64,
    pub title: String,
    pub created_at: String,
    pub duration_ms: i64,
    pub source: MeetingSource,
    pub status: MeetingStatus,
    /// Markdown; `None` when it was off, unavailable, or failed.
    pub summary: Option<String>,
    /// Why the meeting failed.
    pub error: Option<String>,
    /// Where the audio is, when it was kept.
    pub audio_path: Option<String>,
    pub segments: Vec<MeetingSegment>,
    /// The names given to speakers; the others show as "Speaker N".
    pub speakers: Vec<SpeakerName>,
}

async fn repository(db: &Database) -> Result<MeetingRepository, ApiError> {
    Ok(MeetingRepository::new(db.pool().await?))
}

#[tauri::command]
#[specta::specta]
pub async fn start_meeting(app: AppHandle) -> Result<i64, ApiError> {
    Ok(meetings::start(&app).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn stop_meeting(app: AppHandle) -> Result<(), ApiError> {
    Ok(meetings::stop(&app).await?)
}

/// Stop the recording and delete it.
#[tauri::command]
#[specta::specta]
pub async fn discard_meeting(app: AppHandle) -> Result<(), ApiError> {
    Ok(meetings::discard(&app).await?)
}

/// Add an audio file as a meeting and queue it for processing.
#[tauri::command]
#[specta::specta]
pub async fn import_meeting(app: AppHandle, path: String) -> Result<i64, ApiError> {
    Ok(meetings::import(&app, &PathBuf::from(path)).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_meeting_processing(app: AppHandle, id: i64) -> Result<(), ApiError> {
    Ok(meetings::cancel(&app, id).await?)
}

/// Process a failed meeting again.
#[tauri::command]
#[specta::specta]
pub async fn retry_meeting(app: AppHandle, id: i64) -> Result<(), ApiError> {
    Ok(meetings::retry(&app, id).await?)
}

/// Newest first.
#[tauri::command]
#[specta::specta]
pub async fn list_meetings(db: State<'_, Database>) -> Result<Vec<MeetingListItem>, ApiError> {
    Ok(repository(&db)
        .await?
        .list()
        .await?
        .into_iter()
        .map(|meeting| MeetingListItem {
            id: meeting.id,
            title: meeting.title,
            created_at: meeting.created_at.to_string(),
            duration_ms: meeting.duration_ms,
            status: meeting.status,
            has_transcript: meeting.has_transcript,
            has_audio: meeting.has_audio,
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn get_meeting(
    db: State<'_, Database>,
    meetings: State<'_, Meetings>,
    id: i64,
) -> Result<MeetingDetail, ApiError> {
    let repo = repository(&db).await?;
    let meeting = repo
        .get(id)
        .await?
        .ok_or_else(|| ApiError::new("not_found", "That meeting no longer exists."))?;
    let audio_path = meeting
        .audio_file
        .map(|file| meetings.audio_path(&file))
        .filter(|path| path.exists())
        .map(|path| path.to_string_lossy().into_owned());
    Ok(MeetingDetail {
        id: meeting.id,
        title: meeting.title,
        created_at: meeting.created_at.to_string(),
        duration_ms: meeting.duration_ms,
        source: meeting.source,
        status: meeting.status,
        summary: meeting.summary,
        error: meeting.error,
        audio_path,
        segments: repo.segments(id).await?,
        speakers: repo.speaker_names(id).await?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn rename_meeting(
    db: State<'_, Database>,
    id: i64,
    title: String,
) -> Result<(), ApiError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > TITLE_CHARS {
        return Err(ApiError::new(
            "invalid_input",
            "A title takes 1 to 200 characters.",
        ));
    }
    if !repository(&db).await?.rename(id, title).await? {
        return Err(not_found());
    }
    Ok(())
}

/// Name one of a meeting's speakers; an empty name goes back to "Speaker N".
#[tauri::command]
#[specta::specta]
pub async fn rename_speaker(
    db: State<'_, Database>,
    meeting_id: i64,
    speaker: i64,
    name: String,
) -> Result<(), ApiError> {
    let name = name.trim();
    if name.chars().count() > NAME_CHARS {
        return Err(ApiError::new(
            "invalid_input",
            "A name takes up to 60 characters.",
        ));
    }
    if !repository(&db)
        .await?
        .rename_speaker(meeting_id, speaker, name)
        .await?
        && !name.is_empty()
    {
        return Err(ApiError::new(
            "not_found",
            "That meeting has no such speaker.",
        ));
    }
    Ok(())
}

/// Delete a meeting, its audio, and any processing of it.
#[tauri::command]
#[specta::specta]
pub async fn delete_meeting(app: AppHandle, id: i64) -> Result<(), ApiError> {
    Ok(meetings::delete(&app, id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn open_meetings_window(app: AppHandle) -> Result<(), ApiError> {
    crate::platform::tray::show_meetings_window(&app).map_err(|e| {
        log::error!("failed to open the meetings window: {e}");
        ApiError::new("window_failed", "Couldn't open the meetings window.")
    })
}

/// Save a meeting's notes into the user's Downloads folder, never over an
/// existing file. The path it went to.
#[tauri::command]
#[specta::specta]
pub async fn export_meeting(
    app: AppHandle,
    db: State<'_, Database>,
    id: i64,
    format: MeetingExportFormat,
) -> Result<String, ApiError> {
    let repo = repository(&db).await?;
    let meeting = repo.get(id).await?.ok_or_else(not_found)?;
    let segments = repo.segments(id).await?;
    if segments.is_empty() {
        return Err(ApiError::new(
            "nothing_to_export",
            "This meeting has no transcript yet.",
        ));
    }
    let speakers = repo.speaker_names(id).await?;
    let downloads = app.path().download_dir().map_err(|e| {
        log::warn!("downloads folder not found: {e}");
        ApiError::new("io_error", "Couldn't find your Downloads folder.")
    })?;
    let body = notes::render(
        &Notes {
            meeting: &meeting,
            segments: &segments,
            speakers: &speakers,
        },
        format,
    );
    let path = write_new(
        downloads,
        notes::file_name(&meeting, format),
        body.into_bytes(),
    )
    .await
    .map_err(|e| {
        log::warn!("meeting export failed: {e}");
        ApiError::new("io_error", "Couldn't save the export to Downloads.")
    })?;
    Ok(path.to_string_lossy().into_owned())
}

/// Open the file manager with a meeting's audio selected.
#[tauri::command]
#[specta::specta]
pub async fn show_meeting_audio(
    db: State<'_, Database>,
    meetings: State<'_, Meetings>,
    id: i64,
) -> Result<(), ApiError> {
    let meeting = repository(&db)
        .await?
        .get(id)
        .await?
        .ok_or_else(not_found)?;
    let path = meeting
        .audio_file
        .map(|file| meetings.audio_path(&file))
        .filter(|path| path.exists())
        .ok_or_else(|| {
            ApiError::new(
                "audio_missing",
                "This meeting's audio isn't on this PC anymore.",
            )
        })?;
    opener::reveal(path).map_err(|e| {
        log::warn!("reveal meeting audio failed: {e}");
        ApiError::new("open_error", "Couldn't open the folder.")
    })
}

fn not_found() -> ApiError {
    ApiError::new("not_found", "That meeting no longer exists.")
}
