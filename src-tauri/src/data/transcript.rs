use chrono::NaiveDateTime;
use sqlx::SqlitePool;

use crate::data::{history, History, HistoryWrite};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Transcript {
    pub id: i64,
    pub content: String,
    pub word_count: i64,
    pub duration_seconds: Option<f64>,
    /// Display name of the app this was dictated into ("VS Code"). `None` when
    /// the foreground app could not be determined, and for pre-1.17 rows.
    pub target_app: Option<String>,
    pub pinned: bool,
    /// The audio file exists. Set only once it is on disk.
    pub has_audio: bool,
    /// File name of the imported audio; `None` for a dictation.
    pub source_name: Option<String>,
    /// Catalog id of the model that produced the text; `None` before 1.21.
    pub model: Option<String>,
    /// An import whose text is still being transcribed.
    pub pending: bool,
    /// Bumped by every rewrite of the text, so an undo can tell it is stale.
    pub revision: i64,
    pub created_at: NaiveDateTime,
}

/// An import still to be transcribed, with what its job was queued with.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PendingImport {
    pub id: i64,
    pub source_name: Option<String>,
    pub model: Option<String>,
    pub language: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CreateTranscript {
    pub content: String,
    /// Word count pre-computed before insert so stats queries are O(1).
    pub word_count: i64,
    /// Actual recording duration in seconds derived from captured audio samples.
    pub duration_seconds: Option<f64>,
    /// Display name of the app that had focus when recording started.
    pub target_app: Option<String>,
    /// File name of the imported audio, for entries that were not dictated.
    pub source_name: Option<String>,
    /// Catalog id of the model that produced the text.
    pub model: Option<String>,
    /// An import whose text is still to be transcribed.
    pub pending: bool,
    /// The language a pending import transcribes in; `None` lets the model decide.
    pub language: Option<String>,
}

/// Last row of a page — identifies a row, not an index.
///
/// `created_at` must be `SQLite`'s `YYYY-MM-DD HH:MM:SS` text form, which is what
/// [`TranscriptResponse`](crate::recordings::TranscriptResponse) emits, so a
/// cursor echoed back by the frontend compares lexicographically against the column.
#[derive(Debug, Clone, Copy)]
pub struct Cursor<'a> {
    pub created_at: &'a str,
    pub id: i64,
}

/// What History is narrowed to. `from` and `to` are inclusive UTC bounds in
/// `created_at`'s text form; `app` is a `target_app` exactly.
#[derive(Debug, Clone, Copy, Default)]
pub struct Filter<'a> {
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub app: Option<&'a str>,
}

const COLUMNS: &str = "t.id, t.content, t.word_count, t.duration_seconds, t.target_app, t.pinned, t.has_audio, t.source_name, t.model, t.pending, t.revision, t.created_at";

const PENDING_SQL: &str =
    "SELECT id, source_name, model, language FROM transcripts WHERE pending = 1 ORDER BY id";
const WITH_AUDIO_SQL: &str = "SELECT id FROM transcripts WHERE has_audio = 1";
/// Newest by `id`, the audio index's own order; `created_at` would need a sort.
const RELEASE_AUDIO_SQL: &str = "UPDATE transcripts SET has_audio = 0 WHERE id IN (
         SELECT id FROM transcripts WHERE has_audio = 1 AND pinned = 0 AND pending = 0
         ORDER BY id DESC LIMIT -1 OFFSET ?
     ) RETURNING id";

/// Only the conditions that are set: `(? IS NULL OR x >= ?)` hides a bound
/// from the planner, which then scans from the newest row. The cursor is a row
/// value, which SQLite seeks; it scans `a < ? OR (a = ? AND b < ?)`.
fn keyset_sql(sort_desc: bool, cursor: Option<Cursor<'_>>, filter: &Filter<'_>) -> String {
    let (after, order) = if sort_desc {
        ("(created_at, id) < (?, ?)", "DESC")
    } else {
        ("(created_at, id) > (?, ?)", "ASC")
    };
    let conditions: Vec<&str> = [
        (filter.app.is_some(), "target_app = ?"),
        (filter.from.is_some(), "created_at >= ?"),
        (filter.to.is_some(), "created_at <= ?"),
        (cursor.is_some(), after),
    ]
    .into_iter()
    .filter_map(|(set, condition)| set.then_some(condition))
    .collect();
    let filter = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };
    format!(
        "SELECT {COLUMNS}
         FROM transcripts t
         {filter}
         ORDER BY created_at {order}, id {order}
         LIMIT ?"
    )
}

/// `text` as a quoted FTS5 literal.
fn fts_literal(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// The totals and daily words leave out pending imports.
fn totals_unless_pending(pending: bool) -> HistoryWrite {
    if pending {
        HistoryWrite::Rows
    } else {
        HistoryWrite::RowsAndTotals
    }
}

#[derive(Clone)]
pub struct TranscriptRepository {
    pool: SqlitePool,
    history: &'static History,
}

impl TranscriptRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            history: history(),
        }
    }

    pub async fn create(&self, input: CreateTranscript) -> Result<Transcript, sqlx::Error> {
        let write = totals_unless_pending(input.pending);
        let created = sqlx::query_as::<_, Transcript>(
            "INSERT INTO transcripts
               (content, word_count, duration_seconds, target_app, source_name, model, pending, language)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             RETURNING id, content, word_count, duration_seconds, target_app, pinned, has_audio, source_name, model, pending, revision, created_at",
        )
        .bind(input.content)
        .bind(input.word_count)
        .bind(input.duration_seconds)
        .bind(input.target_app)
        .bind(input.source_name)
        .bind(input.model)
        .bind(input.pending)
        .bind(input.language)
        .fetch_one(&self.pool)
        .await?;
        self.history.wrote(write);
        Ok(created)
    }

    pub async fn get_by_id(&self, id: i64) -> Result<Option<Transcript>, sqlx::Error> {
        sqlx::query_as::<_, Transcript>(
            "SELECT id, content, word_count, duration_seconds, target_app, pinned, has_audio, source_name, model, pending, revision, created_at FROM transcripts WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Returns (`total_sessions`, `total_words`, `total_duration_seconds`) from `transcript_stats`.
    pub async fn get_stats(&self) -> Result<(i64, i64, f64), sqlx::Error> {
        sqlx::query_as("SELECT sessions, words, duration_seconds FROM transcript_stats")
            .fetch_one(&self.pool)
            .await
    }

    /// Every app dictated into, most used first.
    pub async fn apps(&self) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT target_app FROM transcripts
             WHERE target_app IS NOT NULL
             GROUP BY target_app
             ORDER BY COUNT(*) DESC, target_app",
        )
        .fetch_all(&self.pool)
        .await
    }

    /// Words dictated per local day over the last `days` days (today included),
    /// oldest first; days with no dictation are absent. `created_at` is UTC, so
    /// `utc_offset_minutes` shifts it into the user's day, and the lower bound is
    /// their local midnight shifted back to UTC so it can seek the keyset index.
    pub async fn daily_words(
        &self,
        days: i64,
        utc_offset_minutes: i64,
        local_date: &str,
    ) -> Result<Vec<(String, i64)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT date(created_at, ?1) AS day, SUM(word_count)
             FROM transcripts
             WHERE pending = 0
               AND created_at >= datetime(?4, ?2, ?3)
               AND created_at < datetime(?4, '+1 day', ?3)
             GROUP BY day
             ORDER BY day",
        )
        .bind(format!("{utc_offset_minutes:+} minutes"))
        .bind(format!("{} days", 1 - days))
        .bind(format!("{:+} minutes", -utc_offset_minutes))
        .bind(local_date)
        .fetch_all(&self.pool)
        .await
    }

    /// Keyset-paginated fetch: returns rows strictly after `cursor`, ordered by the
    /// `(created_at, id)` tuple. Unlike LIMIT/OFFSET, a cursor names a row, so an
    /// insert or delete mid-scroll can't shift the window into repeats or skips.
    pub async fn list_keyset(
        &self,
        limit: i64,
        cursor: Option<Cursor<'_>>,
        filter: &Filter<'_>,
        sort_desc: bool,
    ) -> Result<Vec<Transcript>, sqlx::Error> {
        // Only fixed fragments are interpolated; values bind in `keyset_sql`'s order.
        let sql = keyset_sql(sort_desc, cursor, filter);
        let mut q = sqlx::query_as::<_, Transcript>(sqlx::AssertSqlSafe(sql));
        for value in [filter.app, filter.from, filter.to].into_iter().flatten() {
            q = q.bind(value);
        }
        if let Some(c) = cursor {
            q = q.bind(c.created_at).bind(c.id);
        }
        q.bind(limit).fetch_all(&self.pool).await
    }

    pub async fn delete_by_id(&self, id: i64) -> Result<bool, sqlx::Error> {
        let pending: Option<bool> =
            sqlx::query_scalar("DELETE FROM transcripts WHERE id = ? RETURNING pending")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        self.history
            .wrote(pending.map_or(HistoryWrite::None, totals_unless_pending));
        Ok(pending.is_some())
    }

    /// Replace the text and model and clear `pending`, in one transaction:
    /// returns the replaced text and model, and the row as written, for Undo.
    pub async fn set_text(
        &self,
        id: i64,
        content: &str,
        model: &str,
    ) -> Result<Option<(String, Option<String>, Transcript)>, sqlx::Error> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let before: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT content, model FROM transcripts WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((old_content, old_model)) = before else {
            tx.rollback().await?;
            return Ok(None);
        };
        let word_count = i64::try_from(content.split_whitespace().count()).unwrap_or(i64::MAX);
        let after = sqlx::query_as(
            "UPDATE transcripts
             SET content = ?, word_count = ?, model = ?, pending = 0, revision = revision + 1
             WHERE id = ?
             RETURNING id, content, word_count, duration_seconds, target_app, pinned, has_audio, source_name, model, pending, revision, created_at",
        )
        .bind(content)
        .bind(word_count)
        .bind(model)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        self.history.wrote(HistoryWrite::RowsAndTotals);
        Ok(Some((old_content, old_model, after)))
    }

    /// Put back a transcript's earlier text and model, only while it is still
    /// at `revision`: a later rewrite wins over an older undo.
    pub async fn restore_text(
        &self,
        id: i64,
        revision: i64,
        content: &str,
        model: Option<&str>,
    ) -> Result<bool, sqlx::Error> {
        let word_count = i64::try_from(content.split_whitespace().count()).unwrap_or(i64::MAX);
        let restored = sqlx::query(
            "UPDATE transcripts
             SET content = ?, word_count = ?, model = ?, revision = revision + 1
             WHERE id = ? AND revision = ?",
        )
        .bind(content)
        .bind(word_count)
        .bind(model)
        .bind(id)
        .bind(revision)
        .execute(&self.pool)
        .await?
        .rows_affected();
        self.history
            .wrote(HistoryWrite::RowsAndTotals.if_any(restored));
        Ok(restored > 0)
    }

    /// A pin already as asked writes nothing.
    pub async fn set_pinned(&self, id: i64, pinned: bool) -> Result<(), sqlx::Error> {
        let changed =
            sqlx::query("UPDATE transcripts SET pinned = ?1 WHERE id = ?2 AND pinned IS NOT ?1")
                .bind(pinned)
                .bind(id)
                .execute(&self.pool)
                .await?
                .rows_affected();
        self.history.wrote(HistoryWrite::Rows.if_any(changed));
        Ok(())
    }

    /// Record that `id`'s audio file exists, or no longer does.
    pub async fn set_has_audio(&self, id: i64, has_audio: bool) -> Result<bool, sqlx::Error> {
        let flagged = sqlx::query("UPDATE transcripts SET has_audio = ? WHERE id = ?")
            .bind(has_audio)
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        self.history.wrote(HistoryWrite::Rows.if_any(flagged));
        Ok(flagged > 0)
    }

    pub async fn pending(&self) -> Result<Vec<PendingImport>, sqlx::Error> {
        sqlx::query_as(PENDING_SQL).fetch_all(&self.pool).await
    }

    /// Entries flagged as having saved audio.
    pub async fn ids_with_audio(&self) -> Result<Vec<i64>, sqlx::Error> {
        let rows: Vec<(i64,)> = sqlx::query_as(WITH_AUDIO_SQL).fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Clear and return the audio flags past the newest `keep` (all when
    /// `None`), skipping pinned entries and pending imports. One statement,
    /// so a pin landing meanwhile is respected.
    pub async fn release_audio_beyond(&self, keep: Option<u32>) -> Result<Vec<i64>, sqlx::Error> {
        let rows: Vec<(i64,)> = sqlx::query_as(RELEASE_AUDIO_SQL)
            .bind(keep.map_or(0, i64::from))
            .fetch_all(&self.pool)
            .await?;
        self.history
            .wrote(HistoryWrite::Rows.if_any(rows.len() as u64));
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Transforms a user query into an FTS5 query string: each word plus a
    /// prefix variant (`word*`), OR-ed together.
    ///
    /// Every term is emitted as a **quoted FTS5 string literal** so user input
    /// containing FTS syntax characters (`"`, `-`, `:`, `*`, `(`, `^`, etc.) is
    /// treated as literal text instead of breaking the MATCH grammar.
    pub fn build_fts_query(query: &str) -> String {
        let fts_terms: Vec<String> = query
            .split_whitespace()
            .filter_map(|w| {
                let w_lower = w.to_lowercase();
                // Skip tokens with no FTS-meaningful characters (e.g. lone punctuation),
                // which would otherwise produce an empty quoted literal.
                if !w_lower.chars().any(char::is_alphanumeric) {
                    return None;
                }
                let mut variants: Vec<String> = vec![fts_literal(&w_lower)];

                // Prefix match for partial typing — `*` must sit OUTSIDE the quotes.
                if w_lower.len() >= 3 {
                    variants.push(format!("{}*", fts_literal(&w_lower)));
                }

                Some(variants.join(" OR "))
            })
            .collect();

        fts_terms.join(" OR ")
    }

    /// FTS5 search over the text, app and file name. The filter narrows the
    /// full-text walk itself; dropping matches as they pass reads most of a
    /// common word's.
    ///
    /// Ordered by `rowid` (= `id`), so FTS5 stops at `LIMIT`; `created_at` would
    /// sort every match first. The two agree **only because `created_at` is
    /// never written explicitly**: backdating a row would break this ordering,
    /// the cursor and the date bounds.
    pub async fn search(
        &self,
        query: &str,
        limit: i64,
        cursor: Option<Cursor<'_>>,
        filter: &Filter<'_>,
        sort_desc: bool,
    ) -> Result<Vec<Transcript>, sqlx::Error> {
        // Only fixed fragments are interpolated; the cursor binds after the filter.
        let (after, order) = if sort_desc {
            ("<", "DESC")
        } else {
            (">", "ASC")
        };
        let after = if cursor.is_some() {
            format!("AND transcripts_fts.rowid {after} ?")
        } else {
            String::new()
        };
        let from = if filter.from.is_some() {
            "AND t.created_at >= ?
             AND transcripts_fts.rowid >= (SELECT id FROM transcripts WHERE created_at >= ?
                                           ORDER BY created_at, id LIMIT 1)"
        } else {
            ""
        };
        let to = if filter.to.is_some() {
            "AND t.created_at <= ?
             AND transcripts_fts.rowid <= (SELECT id FROM transcripts WHERE created_at <= ?
                                           ORDER BY created_at DESC, id DESC LIMIT 1)"
        } else {
            ""
        };
        let app = if filter.app.is_some() {
            "AND t.target_app = ?"
        } else {
            ""
        };
        // Punctuation alone has no word to match.
        let query = match filter.app.filter(|app| app.contains(char::is_alphanumeric)) {
            Some(app) => format!("({query}) AND target_app : {}", fts_literal(app)),
            None => query.to_string(),
        };
        let sql = format!(
            "SELECT {COLUMNS}
             FROM transcripts_fts
             JOIN transcripts t ON transcripts_fts.rowid = t.id
             WHERE transcripts_fts MATCH ?
               {from}
               {to}
               {app}
               {after}
             ORDER BY transcripts_fts.rowid {order}
             LIMIT ?"
        );

        let mut q = sqlx::query_as::<_, Transcript>(sqlx::AssertSqlSafe(sql)).bind(query);
        for bound in [filter.from, filter.to].into_iter().flatten() {
            q = q.bind(bound).bind(bound);
        }
        if let Some(app) = filter.app {
            q = q.bind(app);
        }
        if let Some(c) = cursor {
            q = q.bind(c.id);
        }
        q.bind(limit).fetch_all(&self.pool).await
    }
}

#[cfg(test)]
#[path = "../../tests/unit/data/transcript.rs"]
mod tests;
