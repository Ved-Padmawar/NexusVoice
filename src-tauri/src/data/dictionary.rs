use chrono::NaiveDateTime;
use sqlx::SqlitePool;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct DictionaryEntry {
    pub id: i64,
    pub term: String,
    pub replacement: String,
    pub hits: i64,
    pub created_at: NaiveDateTime,
    /// Taken from the user's edits, not added by hand.
    pub learned: bool,
}

#[derive(Debug, Clone)]
pub struct CreateDictionaryEntry {
    pub term: String,
    pub replacement: String,
    pub learned: bool,
}

#[derive(Clone)]
pub struct DictionaryRepository {
    pool: SqlitePool,
}

impl DictionaryRepository {
    pub const fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn create(
        &self,
        input: CreateDictionaryEntry,
    ) -> Result<DictionaryEntry, sqlx::Error> {
        sqlx::query_as::<_, DictionaryEntry>(
            "INSERT INTO dictionary (term, replacement, learned) VALUES (?, ?, ?)
             RETURNING id, term, replacement, hits, created_at, learned",
        )
        .bind(input.term)
        .bind(input.replacement)
        .bind(input.learned)
        .fetch_one(&self.pool)
        .await
    }

    #[cfg(test)]
    pub async fn get_by_term(&self, term: &str) -> Result<Option<DictionaryEntry>, sqlx::Error> {
        sqlx::query_as::<_, DictionaryEntry>(
            "SELECT id, term, replacement, hits, created_at, learned FROM dictionary WHERE term = ?",
        )
        .bind(term)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn list_all(&self) -> Result<Vec<DictionaryEntry>, sqlx::Error> {
        sqlx::query_as::<_, DictionaryEntry>(
            "SELECT id, term, replacement, hits, created_at, learned FROM dictionary",
        )
        .fetch_all(&self.pool)
        .await
    }

    pub async fn delete_by_id(&self, id: i64) -> Result<bool, sqlx::Error> {
        let result = sqlx::query("DELETE FROM dictionary WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Delete a learned row and remember its match `key`, so it stays forgotten.
    pub async fn forget(&self, id: i64, key: &str) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM dictionary WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT OR IGNORE INTO dictionary_forgotten (key) VALUES (?)")
            .bind(key)
            .execute(&mut *tx)
            .await?;
        tx.commit().await
    }

    pub async fn is_forgotten(&self, key: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM dictionary_forgotten WHERE key = ?)")
            .bind(key)
            .fetch_one(&self.pool)
            .await
    }

    /// Edit a row in place, so a rename keeps its id and hit count.
    /// `RowNotFound` when no row has `id`.
    pub async fn update(
        &self,
        id: i64,
        input: CreateDictionaryEntry,
    ) -> Result<DictionaryEntry, sqlx::Error> {
        sqlx::query_as::<_, DictionaryEntry>(
            "UPDATE dictionary SET term = ?, replacement = ?, learned = ? WHERE id = ?
             RETURNING id, term, replacement, hits, created_at, learned",
        )
        .bind(input.term)
        .bind(input.replacement)
        .bind(input.learned)
        .bind(id)
        .fetch_one(&self.pool)
        .await
    }

    /// Increment hit counter for each matched term in a single transaction.
    /// Counts how many times each term appears in the slice (one transcription
    /// could match the same word multiple times), then issues one UPDATE per
    /// distinct term — all inside one BEGIN/COMMIT so it is a single fsync.
    pub async fn increment_hits_batch(&self, terms: &[String]) -> Result<(), sqlx::Error> {
        if terms.is_empty() {
            return Ok(());
        }

        // Tally counts per distinct term (avoids duplicate UPDATE rows)
        let mut counts: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
        for t in terms {
            *counts.entry(t.as_str()).or_insert(0) += 1;
        }

        // Build:  WITH hits(term, n) AS (VALUES (?,?), (?,?), ...)
        //         UPDATE dictionary SET hits = hits + hits.n
        //         FROM hits WHERE dictionary.term = hits.term
        //
        // One statement, one lock, one fsync — O(distinct_terms) bind params.
        let placeholders: String = counts.keys().map(|_| "(?,?)").collect::<Vec<_>>().join(",");

        let sql = format!(
            "WITH matched(term, n) AS (VALUES {placeholders}) \
             UPDATE dictionary SET hits = hits + matched.n \
             FROM matched WHERE dictionary.term = matched.term"
        );

        // Only `(?,?)` repetition is interpolated; every value is bound below.
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for (term, count) in &counts {
            q = q.bind(*term).bind(count);
        }

        let mut tx = self.pool.begin().await?;
        q.execute(&mut *tx).await?;
        tx.commit().await?;

        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/data/dictionary.rs"]
mod tests;
