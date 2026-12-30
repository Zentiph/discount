//! Opening guild databases.

use std::{path::Path, time::Duration};

use sqlx::{
    SqlitePool,
    migrate::Migrator,
    sqlite::{
        SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions,
        SqliteSynchronous,
    },
};

/// The migrations every guild database goes through.
static MIGRATOR: Migrator = sqlx::migrate!();

/// The maximum number of connections per guild.
/// Kept small since SQLite only allows one writer at a time.
const MAX_CONNECTIONS: u32 = 4;

/// How long to wait for another connection's write to finish.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Open a guild's database, creating it if needed and running any migrations it
/// hasn't had yet.
///
/// # Arguments
///
/// - `path` (`&Path`) - The path of the database file.
///
/// # Returns
///
/// - `sqlx::Result<SqlitePool>` - A pool of connections to the database.
///
/// # Errors
///
/// * If the file cannot be opened or created.
/// * If a migration fails, or the database is from a newer version of discount.
pub async fn open(path: &Path) -> sqlx::Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(BUSY_TIMEOUT);
    let pool = SqlitePoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .connect_with(options)
        .await?;

    if let Err(e) = MIGRATOR.run(&pool).await {
        pool.close().await;
        return Err(e.into());
    }
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use tempfile::tempdir;

    use super::*;

    #[tokio::test]
    async fn new_database_has_expected_settings() {
        let dir = tempdir().unwrap();
        let pool = open(&dir.path().join("1.db")).await.unwrap();

        let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(journal, "wal");
        let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(foreign_keys, 1);

        // timestamps are in milliseconds
        let created_at: i64 = sqlx::query_scalar("SELECT created_at FROM meta")
            .fetch_one(&pool)
            .await
            .unwrap();
        let age = Utc::now().timestamp_millis() - created_at;
        assert!((-1_000..60_000).contains(&age), "{age}");

        pool.close().await;
    }

    #[tokio::test]
    async fn reopening_keeps_data() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("1.db");

        let pool = open(&path).await.unwrap();
        sqlx::query(
            "INSERT INTO channel_sync_state VALUES (1, 1234567890123456789, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;

        let pool = open(&path).await.unwrap();
        let last: i64 = sqlx::query_scalar(
            "SELECT last_logged_message_id FROM channel_sync_state",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(last, 1234567890123456789);
        pool.close().await;
    }

    #[tokio::test]
    async fn database_from_newer_version_is_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("1.db");

        let pool = open(&path).await.unwrap();
        sqlx::query(
            "INSERT INTO _sqlx_migrations
             SELECT 9999, description, installed_on, success, checksum,
                    execution_time
             FROM _sqlx_migrations LIMIT 1",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;

        assert!(open(&path).await.is_err());
    }

    #[tokio::test]
    async fn guild_config_is_a_single_row() {
        let dir = tempdir().unwrap();
        let pool = open(&dir.path().join("1.db")).await.unwrap();
        for (id, allowed) in [(1, true), (2, false)] {
            let result =
                sqlx::query("INSERT INTO guild_config VALUES (?, 1, '', 0)")
                    .bind(id)
                    .execute(&pool)
                    .await;
            assert_eq!(result.is_ok(), allowed);
        }
        pool.close().await;
    }
}
