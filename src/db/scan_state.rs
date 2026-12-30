//! Keeps track of how far each channel has been scanned.

use std::collections::HashMap;

use chrono::Utc;
use serenity::all::{ChannelId, MessageId};
use sqlx::{SqliteConnection, SqlitePool};

use crate::db::messages::to_db_id;

/// How far a channel or thread has been scanned.
///
/// # Fields
///
/// - `channel` (`ChannelId`) - The channel or thread.
/// - `through` (`MessageId`) - Every message up to this one has been handled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Checkpoint {
    pub channel: ChannelId,
    pub through: MessageId,
}

/// Get how far each channel has been scanned, starting over if needed.
///
/// # Arguments
///
/// - `pool` (`&SqlitePool`) - The guild's database.
/// - `settings` (`&str`) - The settings that decide what to log. If they're not the same as in the last scan, everything has to be scanned again.
/// - `start_over` (`bool`) - Whether to scan everything again regardless.
///
/// # Returns
///
/// - `sqlx::Result<HashMap<ChannelId, MessageId>>` - The last handled message of each channel. Those that aren't in it haven't been scanned.
///
/// # Errors
///
/// * If the database cannot be read or written to.
pub async fn begin_scan(
    pool: &SqlitePool,
    settings: &str,
    start_over: bool,
) -> sqlx::Result<HashMap<ChannelId, MessageId>> {
    let last: Option<String> =
        sqlx::query_scalar("SELECT scan_settings FROM meta")
            .fetch_one(pool)
            .await?;
    if start_over || last.as_deref() != Some(settings) {
        let mut tx = pool.begin().await?;
        sqlx::query("DELETE FROM channel_sync_state")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE meta SET scan_settings = ?")
            .bind(settings)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }

    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT channel_id, scanned_through_id FROM channel_sync_state
        WHERE channel_id > 0 AND scanned_through_id > 0",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(channel, message)| {
            (
                ChannelId::new(channel.cast_unsigned()),
                MessageId::new(message.cast_unsigned()),
            )
        })
        .collect())
}

/// Save how far a channel has been scanned.
pub(super) async fn save(
    conn: &mut SqliteConnection,
    checkpoint: Checkpoint,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO channel_sync_state
            (channel_id, scanned_through_id, last_synced_at)
        VALUES (?, ?, ?)
        ON CONFLICT (channel_id) DO UPDATE SET
            scanned_through_id = excluded.scanned_through_id,
            last_synced_at = excluded.last_synced_at",
    )
    .bind(to_db_id(checkpoint.channel))
    .bind(to_db_id(checkpoint.through))
    .bind(Utc::now().timestamp_millis())
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;
    use crate::db::guild_db;

    #[tokio::test]
    async fn progress_is_kept_until_settings_change() {
        let dir = tempdir().unwrap();
        let pool = guild_db::open(&dir.path().join("1.db")).await.unwrap();
        let checkpoint = Checkpoint {
            channel: ChannelId::new(5),
            through: MessageId::new(1234567890123456789),
        };
        let saved = HashMap::from([(checkpoint.channel, checkpoint.through)]);
        let save = async || {
            let mut conn = pool.acquire().await.unwrap();
            super::save(&mut conn, checkpoint).await.unwrap();
        };
        let begin = async |settings, start_over| {
            begin_scan(&pool, settings, start_over).await.unwrap()
        };

        assert!(begin("a", false).await.is_empty());
        save().await;
        assert_eq!(begin("a", false).await, saved);
        assert!(begin("b", false).await.is_empty());
        save().await;
        assert_eq!(begin("b", false).await, saved);
        assert!(begin("b", true).await.is_empty());
        pool.close().await;
    }
}
