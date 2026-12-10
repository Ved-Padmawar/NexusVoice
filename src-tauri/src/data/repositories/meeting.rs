use sqlx::SqlitePool;

use crate::data::meeting_writes;
use crate::data::rows::meeting::{
    Meeting, MeetingListed, MeetingSegment, MeetingSource, MeetingStatus, SpeakerName,
};

const COLUMNS: &str =
    "id, title, created_at, duration_ms, source, status, audio_file, summary, error";

pub struct NewMeeting {
    pub title: String,
    pub source: MeetingSource,
    pub status: MeetingStatus,
    pub duration_ms: i64,
    pub audio_file: Option<String>,
}

#[derive(Clone)]
pub struct MeetingRepository {
    pool: SqlitePool,
}

impl MeetingRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn create(&self, input: NewMeeting) -> Result<Meeting, sqlx::Error> {
        let created = sqlx::query_as::<_, Meeting>(sqlx::AssertSqlSafe(format!(
            "INSERT INTO meetings (title, duration_ms, source, status, audio_file)
             VALUES (?, ?, ?, ?, ?)
             RETURNING {COLUMNS}"
        )))
        .bind(input.title)
        .bind(input.duration_ms)
        .bind(input.source)
        .bind(input.status)
        .bind(input.audio_file)
        .fetch_one(&self.pool)
        .await?;
        meeting_writes().wrote();
        Ok(created)
    }

    pub async fn get(&self, id: i64) -> Result<Option<Meeting>, sqlx::Error> {
        sqlx::query_as::<_, Meeting>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM meetings WHERE id = ?"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Newest first.
    pub async fn list(&self) -> Result<Vec<MeetingListed>, sqlx::Error> {
        sqlx::query_as(
            "SELECT m.id, m.title, m.created_at, m.duration_ms, m.status,
                    EXISTS (SELECT 1 FROM meeting_segments s
                            WHERE s.meeting_id = m.id) AS has_transcript,
                    m.audio_file IS NOT NULL AS has_audio
             FROM meetings m
             ORDER BY m.created_at DESC, m.id DESC",
        )
        .fetch_all(&self.pool)
        .await
    }

    pub async fn segments(&self, id: i64) -> Result<Vec<MeetingSegment>, sqlx::Error> {
        sqlx::query_as(
            "SELECT speaker, start_ms, end_ms, text FROM meeting_segments
             WHERE meeting_id = ? ORDER BY start_ms, id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
    }

    pub async fn speaker_names(&self, id: i64) -> Result<Vec<SpeakerName>, sqlx::Error> {
        sqlx::query_as(
            "SELECT speaker, name FROM meeting_speakers WHERE meeting_id = ? ORDER BY speaker",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
    }

    /// Meetings a quit left unfinished: recording, queued or processing.
    pub async fn unfinished(&self) -> Result<Vec<Meeting>, sqlx::Error> {
        sqlx::query_as::<_, Meeting>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM meetings
             WHERE status IN ('recording', 'queued', 'processing') ORDER BY id"
        )))
        .fetch_all(&self.pool)
        .await
    }

    /// Move a meeting to `status`, forgetting an earlier failure.
    pub async fn set_status(&self, id: i64, status: MeetingStatus) -> Result<bool, sqlx::Error> {
        let changed = sqlx::query("UPDATE meetings SET status = ?, error = NULL WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected()
            > 0;
        wrote_if(changed);
        Ok(changed)
    }

    /// A recording ended: its length and file are known, and it waits to be
    /// processed.
    pub async fn set_recorded(
        &self,
        id: i64,
        duration_ms: i64,
        audio_file: &str,
    ) -> Result<bool, sqlx::Error> {
        let changed = sqlx::query(
            "UPDATE meetings SET duration_ms = ?, audio_file = ?, status = 'queued', error = NULL
             WHERE id = ?",
        )
        .bind(duration_ms)
        .bind(audio_file)
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0;
        wrote_if(changed);
        Ok(changed)
    }

    pub async fn fail(&self, id: i64, error: &str) -> Result<bool, sqlx::Error> {
        let changed = sqlx::query("UPDATE meetings SET status = 'failed', error = ? WHERE id = ?")
            .bind(error)
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected()
            > 0;
        wrote_if(changed);
        Ok(changed)
    }

    /// Replace a meeting's lines with `segments` and mark it done, in one
    /// transaction. Names given to speakers of an earlier run no longer fit.
    /// `audio_file` is what remains of its audio. False when the meeting was
    /// deleted meanwhile.
    pub async fn complete(
        &self,
        id: i64,
        segments: &[MeetingSegment],
        summary: Option<&str>,
        audio_file: Option<&str>,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let changed = sqlx::query(
            "UPDATE meetings SET status = 'done', error = NULL, summary = ?, audio_file = ?
             WHERE id = ?",
        )
        .bind(summary)
        .bind(audio_file)
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0;
        if changed {
            for table in ["meeting_segments", "meeting_speakers"] {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "DELETE FROM {table} WHERE meeting_id = ?"
                )))
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            for segment in segments {
                sqlx::query(
                    "INSERT INTO meeting_segments (meeting_id, speaker, start_ms, end_ms, text)
                     VALUES (?, ?, ?, ?, ?)",
                )
                .bind(id)
                .bind(segment.speaker)
                .bind(segment.start_ms)
                .bind(segment.end_ms)
                .bind(&segment.text)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
        wrote_if(changed);
        Ok(changed)
    }

    pub async fn rename(&self, id: i64, title: &str) -> Result<bool, sqlx::Error> {
        let changed = sqlx::query("UPDATE meetings SET title = ? WHERE id = ?")
            .bind(title)
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected()
            > 0;
        wrote_if(changed);
        Ok(changed)
    }

    /// Name a speaker the meeting has; an empty `name` removes the name.
    /// False when the meeting has no such speaker.
    pub async fn rename_speaker(
        &self,
        id: i64,
        speaker: i64,
        name: &str,
    ) -> Result<bool, sqlx::Error> {
        let changed = if name.is_empty() {
            sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker = ?")
                .bind(id)
                .bind(speaker)
                .execute(&self.pool)
                .await?
        } else {
            sqlx::query(
                "INSERT INTO meeting_speakers (meeting_id, speaker, name)
                 SELECT ?1, ?2, ?3
                 WHERE EXISTS (SELECT 1 FROM meeting_segments WHERE meeting_id = ?1 AND speaker = ?2)
                 ON CONFLICT (meeting_id, speaker) DO UPDATE SET name = excluded.name",
            )
            .bind(id)
            .bind(speaker)
            .bind(name)
            .execute(&self.pool)
            .await?
        }
        .rows_affected()
            > 0;
        wrote_if(changed);
        Ok(changed)
    }

    /// Delete a meeting; its audio file name, when it has one, if it existed.
    pub async fn delete(&self, id: i64) -> Result<Option<Option<String>>, sqlx::Error> {
        let deleted: Option<Option<String>> =
            sqlx::query_scalar("DELETE FROM meetings WHERE id = ? RETURNING audio_file")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        wrote_if(deleted.is_some());
        Ok(deleted)
    }
}

fn wrote_if(changed: bool) {
    if changed {
        meeting_writes().wrote();
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/data/repositories/meeting.rs"]
mod tests;
