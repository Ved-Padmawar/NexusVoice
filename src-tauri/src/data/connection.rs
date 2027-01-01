use std::path::Path;
use std::time::Duration;

use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};

/// SQLite's suggested cap on the rows `PRAGMA optimize` samples per index.
const ANALYSIS_LIMIT: u32 = 400;

pub async fn create_pool(database_url: &str) -> Result<SqlitePool, sqlx::Error> {
    let options = SqliteConnectOptions::new()
        .filename(database_url.trim_start_matches("sqlite://"))
        .create_if_missing(true)
        .busy_timeout(Duration::from_secs(5))
        // Per-connection pragma: run once through the pool it reaches one
        // connection. sqlx already enables foreign_keys on each.
        .synchronous(SqliteSynchronous::Normal)
        // A tray app rarely closes cleanly, so `init_database` also optimizes.
        .optimize_on_close(true, ANALYSIS_LIMIT);

    SqlitePoolOptions::new()
        .max_connections(5)
        .min_connections(1)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(options)
        .await
}

/// Configure PRAGMAs and run migrations. Pure — no file system access.
pub async fn init_database(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    // Persisted in the database file, so one connection setting it is enough.
    sqlx::query("PRAGMA journal_mode = WAL;")
        .execute(pool)
        .await?;

    reconcile_ledger(pool).await?;

    let migrator = sqlx::migrate!("src/data/migrations");
    if column_names(pool, "transcripts").await?.is_empty() {
        // 0003's triggers read late columns the original schema lacks.
        migrator
            .run_to(2, pool)
            .await
            .map_err(|err| sqlx::Error::Migrate(Box::new(err)))?;
        add_missing_columns(pool).await?;
    }

    migrator
        .run(pool)
        .await
        .map_err(|err| sqlx::Error::Migrate(Box::new(err)))?;

    // 0x10002: also analyze tables never analyzed, as on a first launch.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "PRAGMA analysis_limit = {ANALYSIS_LIMIT}; PRAGMA optimize = 0x10002;"
    )))
    .execute(pool)
    .await?;
    Ok(())
}

/// Columns a database may lack, with their definitions: ones that predate the
/// squashed schema, and ones added since without editing a checksummed migration.
const LATE_COLUMNS: &[(&str, &str, &str)] = &[
    ("transcripts", "duration_seconds", "REAL"),
    ("transcripts", "word_count", "INTEGER NOT NULL DEFAULT 0"),
    ("transcripts", "target_app", "TEXT"),
    ("transcripts", "pinned", "INTEGER NOT NULL DEFAULT 0"),
    ("transcripts", "has_audio", "INTEGER NOT NULL DEFAULT 0"),
    ("transcripts", "source_name", "TEXT"),
    ("transcripts", "model", "TEXT"),
    ("transcripts", "pending", "INTEGER NOT NULL DEFAULT 0"),
    ("transcripts", "language", "TEXT"),
    ("transcripts", "revision", "INTEGER NOT NULL DEFAULT 0"),
    ("dictionary", "hits", "INTEGER NOT NULL DEFAULT 0"),
    ("dictionary", "learned", "INTEGER NOT NULL DEFAULT 0"),
];

async fn column_names(pool: &SqlitePool, table: &str) -> Result<Vec<String>, sqlx::Error> {
    // The table name is a literal from `LATE_COLUMNS`, never user input.
    let rows: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{table}')"
    )))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(name,)| name).collect())
}

/// Replay the `ADD COLUMN`s that introduced them, which `CREATE TABLE IF NOT
/// EXISTS` would skip, reaching the squashed schema without losing the rows.
async fn add_missing_columns(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    for (table, column, definition) in LATE_COLUMNS {
        let columns = column_names(pool, table).await?;
        // No table yet: the migrator creates it with every column.
        if columns.is_empty() || columns.iter().any(|c| c == column) {
            continue;
        }
        log::info!("adding missing column {table}.{column}");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE {table} ADD COLUMN {column} {definition}"
        )))
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Make the ledger agree with this build's migrations. Every migration is
/// idempotent, so a ledger that disagrees (pre-squash history, line endings
/// that changed a checksum, an edited migration, a half-applied run) is
/// dropped and the migrator replays them over the existing schema. Rows are
/// never touched. This is the only upgrade path.
async fn reconcile_ledger(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    add_missing_columns(pool).await?;

    let has_ledger: Option<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations'",
    )
    .fetch_optional(pool)
    .await?;
    if has_ledger.is_none() {
        return Ok(()); // Fresh database; the migrator will stamp it.
    }

    let migrator = sqlx::migrate!("src/data/migrations");
    let applied: Vec<(i64, Vec<u8>, bool)> =
        sqlx::query_as("SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await?;
    // In order: a gap replays everything after it, or 0002 would overwrite
    // 0003's totals.
    let in_step = applied.len() <= migrator.iter().count()
        && applied
            .iter()
            .zip(migrator.iter())
            .all(|((version, checksum, success), migration)| {
                *success
                    && migration.version == *version
                    && migration.checksum.as_ref() == checksum.as_slice()
            });
    if in_step {
        return Ok(());
    }

    log::info!("rebuilding the migration ledger ({} rows)", applied.len());

    let mut tx = pool.begin().await?;
    // A database predating the auth removal still carries these.
    // app_session references users(id), so it goes first.
    for drop in [
        "DROP TABLE IF EXISTS app_session",
        "DROP TABLE IF EXISTS refresh_tokens",
        "DROP TABLE IF EXISTS word_frequency",
        "DROP INDEX IF EXISTS idx_users_email",
        "DROP TABLE IF EXISTS users",
        "DELETE FROM _sqlx_migrations",
    ] {
        sqlx::query(drop).execute(&mut *tx).await?;
    }
    tx.commit().await
}

/// Open and migrate without ever replacing a user's history. An incompatible
/// ledger needs an explicit supported upgrade (or a newer application), not a
/// fresh empty database. Closing on error also checkpoints the WAL safely.
pub async fn open_database(db_path: &Path) -> Result<SqlitePool, String> {
    let db_url = format!("sqlite://{}", db_path.to_string_lossy().replace('\\', "/"));
    let pool = create_pool(&db_url)
        .await
        .map_err(|e| format!("database init failed: {e}"))?;
    if let Err(e) = init_database(&pool).await {
        pool.close().await;
        return Err(format!(
            "database migrations failed; original history retained: {e}"
        ));
    }
    Ok(pool)
}

#[cfg(test)]
#[path = "../../tests/unit/data/connection.rs"]
mod tests;
