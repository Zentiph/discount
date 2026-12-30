//! Writes live changes to guild databases in batches.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use chrono::{DateTime, Utc};
use serenity::all::{GuildId, MessageId, UserId};
use sqlx::{SqliteConnection, SqlitePool};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, timeout_at},
};
use tracing::{debug, error, warn};

use crate::db::{
    manager::DbManager,
    messages::{
        MessageFields, MessageRow, OnDuplicate, ReactorRow, store_message,
        store_reactor, to_db_id, update_message,
    },
    names::{ChannelRow, UserRow, store_channel, store_guild},
};

/// The most changes to write at once.
const BATCH_SIZE: usize = 100;

/// The longest a change waits for others to be written with.
const FLUSH_INTERVAL: Duration = Duration::from_secs(1);

/// How many changes can wait per guild before senders have to wait too.
const QUEUE_SIZE: usize = 1000;

/// A change to a guild's database.
///
/// Changes to messages that aren't stored do nothing.
///
/// # Variants
///
/// - `Insert` - Store a new message.
/// - `Edit` - Update the collected fields of a message.
/// - `Delete` - Mark messages as deleted.
/// - `AddReaction` - Count one more of a reaction, and store who added it if `user` is set.
/// - `RemoveReaction` - Count one less of a reaction, and forget that `user` added it.
/// - `ClearReactions` - Remove all reactions with an emoji, or every reaction if it's `None`.
/// - `Channels` - Store channels, or update them.
/// - `Guild` - Update the guild's name and icon.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum WriteOp {
    Insert(Box<MessageRow>),
    Edit {
        id: MessageId,
        fields: Box<MessageFields>,
    },
    Delete {
        ids: Vec<MessageId>,
        at: DateTime<Utc>,
    },
    AddReaction {
        id: MessageId,
        emoji: String,
        name: Option<String>,
        user: Option<Box<UserRow>>,
    },
    RemoveReaction {
        id: MessageId,
        emoji: String,
        user: Option<UserId>,
    },
    ClearReactions {
        id: MessageId,
        emoji: Option<String>,
    },
    Channels(Vec<ChannelRow>),
    Guild {
        name: String,
        icon: Option<String>,
    },
}
impl WriteOp {
    /// Make this change.
    async fn apply(&self, conn: &mut SqliteConnection) -> sqlx::Result<()> {
        match self {
            Self::Insert(row) => {
                store_message(conn, row, OnDuplicate::Skip).await?;
            }
            Self::Edit { id, fields } => {
                update_message(conn, *id, fields).await?;
            }
            Self::Delete { ids, at } => {
                for id in ids {
                    sqlx::query(
                        "UPDATE messages SET deleted_at = ?
                        WHERE id = ? AND deleted_at IS NULL",
                    )
                    .bind(at.timestamp_millis())
                    .bind(to_db_id(*id))
                    .execute(&mut *conn)
                    .await?;
                }
            }
            Self::AddReaction {
                id,
                emoji,
                name,
                user,
            } => {
                sqlx::query(
                    "INSERT INTO message_reactions
                        (message_id, emoji, emoji_name, count)
                    SELECT id, ?, ?, 1 FROM messages WHERE id = ?
                    ON CONFLICT (message_id, emoji) DO UPDATE SET
                        count = count + 1",
                )
                .bind(emoji)
                .bind(name.as_deref())
                .bind(to_db_id(*id))
                .execute(&mut *conn)
                .await?;
                if let Some(user) = user {
                    let reactor = ReactorRow {
                        emoji: emoji.clone(),
                        user: (**user).clone(),
                    };
                    store_reactor(conn, *id, &reactor).await?;
                }
            }
            Self::RemoveReaction { id, emoji, user } => {
                for sql in [
                    "UPDATE message_reactions SET count = count - 1
                    WHERE message_id = ? AND emoji = ?",
                    "DELETE FROM message_reactions
                    WHERE message_id = ? AND emoji = ? AND count <= 0",
                ] {
                    sqlx::query(sql)
                        .bind(to_db_id(*id))
                        .bind(emoji)
                        .execute(&mut *conn)
                        .await?;
                }
                sqlx::query(
                    "DELETE FROM message_reactors
                    WHERE message_id = ? AND emoji = ? AND user_id = ?",
                )
                .bind(to_db_id(*id))
                .bind(emoji)
                .bind(user.map(to_db_id))
                .execute(conn)
                .await?;
            }
            Self::ClearReactions { id, emoji } => {
                for sql in [
                    "DELETE FROM message_reactions
                    WHERE message_id = ?1 AND (?2 IS NULL OR emoji = ?2)",
                    "DELETE FROM message_reactors
                    WHERE message_id = ?1 AND (?2 IS NULL OR emoji = ?2)",
                ] {
                    sqlx::query(sql)
                        .bind(to_db_id(*id))
                        .bind(emoji.as_deref())
                        .execute(&mut *conn)
                        .await?;
                }
            }
            Self::Channels(channels) => {
                for channel in channels {
                    store_channel(conn, channel).await?;
                }
            }
            Self::Guild { name, icon } => {
                store_guild(conn, name, icon.as_deref()).await?;
            }
        }
        Ok(())
    }
}

/// A guild's queue, and the task writing what's in it.
#[derive(Debug)]
struct Writer {
    queue: mpsc::Sender<WriteOp>,
    task: JoinHandle<()>,
}
impl Writer {
    /// Write everything left in the queue, then stop.
    async fn finish(self) {
        drop(self.queue);
        if let Err(e) = self.task.await {
            error!("A database writer crashed: {e}");
        }
    }
}

/// Writes changes to every guild's database in the background.
#[derive(Debug)]
pub struct GuildWriters {
    db_manager: Arc<DbManager>,
    /// `None` once closed for good.
    writers: Mutex<Option<HashMap<GuildId, Writer>>>,
}
impl GuildWriters {
    /// Create a new `GuildWriters`.
    ///
    /// # Arguments
    ///
    /// - `db_manager` (`Arc<DbManager>`) - Where to get databases from.
    ///
    /// # Returns
    ///
    /// - `Self` - The writers.
    pub fn new(db_manager: Arc<DbManager>) -> Self {
        Self {
            db_manager,
            writers: Mutex::new(Some(HashMap::new())),
        }
    }

    /// Queue a change to a guild's database. Only waits if the queue is full.
    ///
    /// # Arguments
    ///
    /// - `guild` (`GuildId`) - The guild.
    /// - `op` (`WriteOp`) - The change.
    pub async fn send(&self, guild: GuildId, op: WriteOp) {
        let queue = {
            let mut writers = self.lock_writers();
            let Some(writers) = writers.as_mut() else {
                debug!("Dropped a change in guild {guild}, since it's closing");
                return;
            };
            let writer = writers.entry(guild).or_insert_with(|| {
                let (queue, receiver) = mpsc::channel(QUEUE_SIZE);
                let db_manager = Arc::clone(&self.db_manager);
                let task = tokio::spawn(run(db_manager, guild, receiver));
                Writer { queue, task }
            });
            writer.queue.clone()
        };
        if queue.send(op).await.is_err() {
            error!("Lost a change in guild {guild}: its writer has stopped");
        }
    }

    /// Finish writing a guild's changes.
    ///
    /// # Arguments
    ///
    /// - `guild` (`GuildId`) - The guild.
    pub async fn close(&self, guild: GuildId) {
        let writer = self
            .lock_writers()
            .as_mut()
            .and_then(|writers| writers.remove(&guild));
        if let Some(writer) = writer {
            writer.finish().await;
        }
    }

    /// Finish writing every guild's changes. Changes sent after are dropped.
    pub async fn close_all(&self) {
        let writers = self.lock_writers().take().unwrap_or_default();
        for writer in writers.into_values() {
            writer.finish().await;
        }
    }

    /// Lock the map of writers.
    fn lock_writers(&self) -> MutexGuard<'_, Option<HashMap<GuildId, Writer>>> {
        // the map is never left half-changed, so it's fine after a panic
        self.writers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Write a guild's changes in batches until its queue is closed.
async fn run(
    db_manager: Arc<DbManager>,
    guild: GuildId,
    mut queue: mpsc::Receiver<WriteOp>,
) {
    while let Some(first) = queue.recv().await {
        let mut ops = vec![first];
        let deadline = Instant::now() + FLUSH_INTERVAL;
        while ops.len() < BATCH_SIZE {
            match timeout_at(deadline, queue.recv()).await {
                Ok(Some(op)) => ops.push(op),
                Ok(None) | Err(_) => break,
            }
        }

        match db_manager.get(guild).await {
            Ok(pool) => write(&pool, guild, &ops).await,
            Err(e) => error!(
                "Lost {} changes in guild {guild}: cannot open its database: {e}",
                ops.len()
            ),
        }
    }
}

/// Write changes in one transaction, or one by one if that fails, so that a bad
/// one doesn't take the others with it.
async fn write(pool: &SqlitePool, guild: GuildId, ops: &[WriteOp]) {
    let Err(e) = write_batch(pool, ops).await else {
        return;
    };
    warn!("Failed to write a batch in guild {guild}, writing one by one: {e}");
    for op in ops {
        if let Err(e) = write_batch(pool, std::slice::from_ref(op)).await {
            error!("Lost a change in guild {guild}: {e}");
        }
    }
}

/// Write changes in one transaction.
async fn write_batch(pool: &SqlitePool, ops: &[WriteOp]) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    for op in ops {
        op.apply(&mut tx).await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use serenity::all::ChannelId;
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::db::messages::EmojiCount;

    const GUILD: GuildId = GuildId::new(1);

    fn setup() -> (TempDir, Arc<DbManager>, GuildWriters) {
        let dir = tempdir().unwrap();
        let db = Arc::new(DbManager::new(dir.path()));
        let writers = GuildWriters::new(Arc::clone(&db));
        (dir, db, writers)
    }

    fn user(id: u64) -> UserRow {
        UserRow {
            id: UserId::new(id),
            username: "someone".into(),
            global_name: None,
            is_bot: false,
            avatar: None,
            member: None,
        }
    }

    fn insert(id: u64) -> WriteOp {
        WriteOp::Insert(Box::new(MessageRow {
            id: MessageId::new(id),
            channel_id: ChannelId::new(2),
            author: user(3),
            created_at: DateTime::UNIX_EPOCH,
            kind: 0,
            is_bot: false,
            is_webhook: false,
            fields: MessageFields {
                reactions: Some(vec![]),
                ..Default::default()
            },
        }))
    }

    /// Apply changes to a new database, then run a query on it.
    async fn after<T>(ops: Vec<WriteOp>, query: &'static str) -> Vec<T>
    where
        T: for<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow> + Send + Unpin,
    {
        let (_dir, db, writers) = setup();
        for op in ops {
            writers.send(GUILD, op).await;
        }
        writers.close_all().await;
        let pool = db.get(GUILD).await.unwrap();
        let rows = sqlx::query_as(query).fetch_all(&pool).await.unwrap();
        db.close_all().await;
        rows
    }

    #[tokio::test]
    async fn closing_writes_everything_queued() {
        // more than one batch
        let ops = (1..=250).map(insert).collect();
        let counts: Vec<(i64,)> =
            after(ops, "SELECT COUNT(*) FROM messages").await;
        assert_eq!(counts, [(250,)]);
    }

    #[tokio::test]
    async fn changes_are_written_without_closing() {
        let (_dir, db, writers) = setup();
        writers.send(GUILD, insert(1)).await;
        let pool = db.get(GUILD).await.unwrap();

        let written = async {
            loop {
                let count: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM messages")
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                if count == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(20), written)
            .await
            .unwrap();
        writers.close_all().await;
        db.close_all().await;
    }

    #[tokio::test]
    async fn changes_after_closing_are_dropped() {
        let (_dir, db, writers) = setup();
        writers.close_all().await;
        writers.send(GUILD, insert(1)).await;
        assert!(writers.lock_writers().is_none());
        db.close_all().await;
    }

    #[tokio::test]
    async fn closed_guild_can_be_written_to_again() {
        let (_dir, db, writers) = setup();
        for id in [1, 2] {
            writers.send(GUILD, insert(id)).await;
            writers.close(GUILD).await;
            db.close(GUILD).await;
        }
        let pool = db.get(GUILD).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 2);
        db.close_all().await;
    }

    #[tokio::test]
    async fn one_bad_change_does_not_lose_the_rest() {
        let mut bad = insert(2);
        if let WriteOp::Insert(row) = &mut bad {
            let emoji = EmojiCount {
                emoji: "👍".into(),
                name: None,
                count: 1,
            };
            // the same emoji can't be counted twice
            row.fields.reactions = Some(vec![emoji.clone(), emoji]);
        }
        let ids: Vec<(i64,)> = after(
            vec![insert(1), bad, insert(3)],
            "SELECT id FROM messages ORDER BY id",
        )
        .await;
        assert_eq!(ids, [(1,), (3,)]);
    }

    #[tokio::test]
    async fn edits_and_deletes() {
        let edit = |id| WriteOp::Edit {
            id: MessageId::new(id),
            fields: Box::new(MessageFields {
                content: Some("new".into()),
                emojis: Some(vec![EmojiCount {
                    emoji: "👍".into(),
                    name: None,
                    count: 1,
                }]),
                ..Default::default()
            }),
        };
        let delete = |ids: &[u64], ms| WriteOp::Delete {
            ids: ids.iter().map(|&id| MessageId::new(id)).collect(),
            at: DateTime::from_timestamp_millis(ms).unwrap(),
        };
        let rows: Vec<(i64, Option<String>, Option<i64>)> = after(
            vec![
                insert(1),
                insert(2),
                insert(3),
                edit(1),
                edit(99), // not stored
                delete(&[2, 3, 99], 500),
                delete(&[2], 900), // keeps the first time
            ],
            "SELECT id, content, deleted_at FROM messages ORDER BY id",
        )
        .await;
        assert_eq!(
            rows,
            [
                (1, Some("new".into()), None),
                (2, None, Some(500)),
                (3, None, Some(500)),
            ]
        );
    }

    #[tokio::test]
    async fn reactions_are_counted() {
        let id = MessageId::new;
        let add = |message, emoji: &str| WriteOp::AddReaction {
            id: id(message),
            emoji: emoji.into(),
            name: None,
            user: None,
        };
        let remove = |message, emoji: &str| WriteOp::RemoveReaction {
            id: id(message),
            emoji: emoji.into(),
            user: None,
        };
        let clear = |message, emoji: Option<&str>| WriteOp::ClearReactions {
            id: id(message),
            emoji: emoji.map(Into::into),
        };
        let rows: Vec<(i64, String, i64)> = after(
            vec![
                insert(1),
                add(1, "a"),
                add(1, "a"),
                add(1, "a"),
                remove(1, "a"),
                add(1, "b"),
                remove(1, "b"),
                remove(1, "never added"),
                add(99, "a"), // not stored
                insert(2),
                add(2, "a"),
                add(2, "b"),
                clear(2, Some("a")),
                insert(3),
                add(3, "a"),
                add(3, "b"),
                clear(3, None),
            ],
            "SELECT message_id, emoji, count FROM message_reactions
            ORDER BY message_id, emoji",
        )
        .await;
        assert_eq!(rows, [(1, "a".into(), 2), (2, "b".into(), 1)]);
    }

    #[tokio::test]
    async fn reactors_are_tracked() {
        let id = MessageId::new;
        let add = |message, emoji: &str, by| WriteOp::AddReaction {
            id: id(message),
            emoji: emoji.into(),
            name: None,
            user: Some(Box::new(user(by))),
        };
        let remove = |message, emoji: &str, by| WriteOp::RemoveReaction {
            id: id(message),
            emoji: emoji.into(),
            user: Some(UserId::new(by)),
        };
        let clear = |message, emoji: Option<&str>| WriteOp::ClearReactions {
            id: id(message),
            emoji: emoji.map(Into::into),
        };
        let rows: Vec<(i64, String, i64)> = after(
            vec![
                insert(1),
                add(1, "a", 10),
                add(1, "a", 11),
                add(1, "b", 10),
                remove(1, "a", 10),
                add(99, "a", 10), // not stored
                insert(2),
                add(2, "a", 10),
                add(2, "b", 10),
                clear(2, Some("a")),
                insert(3),
                add(3, "a", 10),
                clear(3, None),
            ],
            "SELECT message_id, emoji, user_id FROM message_reactors
            ORDER BY message_id, emoji",
        )
        .await;
        assert_eq!(
            rows,
            [
                (1, "a".into(), 11),
                (1, "b".into(), 10),
                (2, "b".into(), 10)
            ]
        );
    }
}
