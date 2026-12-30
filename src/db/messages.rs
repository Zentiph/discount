//! Storing messages.

use chrono::{DateTime, Utc};
use serenity::all::{AttachmentId, ChannelId, MessageId, UserId};
use sqlx::{SqliteConnection, SqlitePool};

use crate::{
    config::guild_config::GuildConfig,
    db::scan_state::{self, Checkpoint},
};

/// A message as stored in a guild's database.
///
/// # Fields
///
/// - `id` (`MessageId`) - The message's ID.
/// - `channel_id` (`ChannelId`) - The channel, or the parent channel if sent in a thread.
/// - `author_id` (`UserId`) - The author's ID.
/// - `created_at` (`DateTime<Utc>`) - When the message was sent.
/// - `kind` (`u8`) - Discord's numeric message type.
/// - `is_bot` (`bool`) - Whether the author is a bot.
/// - `is_webhook` (`bool`) - Whether the author is a webhook.
/// - `fields` (`MessageFields`) - The optional fields.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MessageRow {
    pub id: MessageId,
    pub channel_id: ChannelId,
    pub author_id: UserId,
    pub created_at: DateTime<Utc>,
    pub kind: u8,
    pub is_bot: bool,
    pub is_webhook: bool,
    pub fields: MessageFields,
}

/// The optional fields of a message, which are `None` if they're not collected.
///
/// # Fields
///
/// - `thread_id` (`Option<ChannelId>`) - The thread or forum post, if sent in one.
/// - `reply_to_id` (`Option<MessageId>`) - The message this replies to.
/// - `edited_at` (`Option<DateTime<Utc>>`) - When the message was last edited.
/// - `deleted_at` (`Option<DateTime<Utc>>`) - When the message was deleted.
/// - `content` (`Option<String>`) - The message's text.
/// - `char_count` (`Option<u32>`) - The number of characters in the text.
/// - `word_count` (`Option<u32>`) - The number of words in the text.
/// - `attachment_count` (`Option<u32>`) - The number of attachments.
/// - `embed_count` (`Option<u32>`) - The number of embeds.
/// - `sticker_count` (`Option<u32>`) - The number of stickers.
/// - `mention_count` (`Option<u32>`) - The number of mentions.
/// - `has_link` (`Option<bool>`) - Whether the text contains a link.
/// - `attachments` (`Option<Vec<AttachmentRow>>`) - Metadata of the attachments.
/// - `reactions` (`Option<Vec<EmojiCount>>`) - The reactions on the message.
/// - `emojis` (`Option<Vec<EmojiCount>>`) - The emojis used in the text.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct MessageFields {
    pub thread_id: Option<ChannelId>,
    pub reply_to_id: Option<MessageId>,
    pub edited_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub content: Option<String>,
    pub char_count: Option<u32>,
    pub word_count: Option<u32>,
    pub attachment_count: Option<u32>,
    pub embed_count: Option<u32>,
    pub sticker_count: Option<u32>,
    pub mention_count: Option<u32>,
    pub has_link: Option<bool>,

    pub attachments: Option<Vec<AttachmentRow>>,
    pub reactions: Option<Vec<EmojiCount>>,
    pub emojis: Option<Vec<EmojiCount>>,
}

/// Metadata of an attachment.
///
/// # Fields
///
/// - `id` (`AttachmentId`) - The attachment's ID.
/// - `content_type` (`Option<String>`) - The media type, if Discord knows it.
/// - `size` (`u32`) - The size in bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AttachmentRow {
    pub id: AttachmentId,
    pub content_type: Option<String>,
    pub size: u32,
}

/// How many times an emoji was used on or in a message.
///
/// # Fields
///
/// - `emoji` (`String`) - The emoji itself, or the ID of a custom emoji.
/// - `name` (`Option<String>`) - The name of a custom emoji.
/// - `count` (`u32`) - The number of uses.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EmojiCount {
    pub emoji: String,
    pub name: Option<String>,
    pub count: u32,
}

/// What to do with a message that's already stored.
///
/// # Variants
///
/// - `Skip` - Leave the stored message as it is.
/// - `Update` - Overwrite the fields that are collected now, and keep the stored values of those that aren't.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnDuplicate {
    Skip,
    Update,
}
impl OnDuplicate {
    /// Get what a guild wants to happen when scanning stored messages again.
    ///
    /// # Arguments
    ///
    /// - `config` (`&GuildConfig`) - The guild's config.
    ///
    /// # Returns
    ///
    /// - `Self` - `Update` if `update_on_rescan` is on, otherwise `Skip`.
    pub fn for_rescan(config: &GuildConfig) -> Self {
        if config.update_on_rescan {
            Self::Update
        } else {
            Self::Skip
        }
    }
}

/// The result of storing messages.
///
/// # Fields
///
/// - `inserted` (`usize`) - The number of messages that were new.
/// - `updated` (`usize`) - The number of already stored messages that were updated.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct StoreCounts {
    pub inserted: usize,
    pub updated: usize,
}
impl std::ops::AddAssign for StoreCounts {
    fn add_assign(&mut self, other: Self) {
        self.inserted += other.inserted;
        self.updated += other.updated;
    }
}

/// Store messages in a single transaction.
///
/// # Arguments
///
/// - `pool` (`&SqlitePool`) - The guild's database.
/// - `messages` (`&[MessageRow]`) - The messages to store.
/// - `on_duplicate` (`OnDuplicate`) - What to do with messages that are already stored.
/// - `checkpoint` (`Option<Checkpoint>`) - The progress of a scan to save along with the messages.
///
/// # Returns
///
/// - `sqlx::Result<StoreCounts>` - How many messages were inserted and updated.
///
/// # Errors
///
/// * If the database cannot be written to. Nothing is stored in this case.
pub async fn store_messages(
    pool: &SqlitePool,
    messages: &[MessageRow],
    on_duplicate: OnDuplicate,
    checkpoint: Option<Checkpoint>,
) -> sqlx::Result<StoreCounts> {
    let mut tx = pool.begin().await?;
    let mut counts = StoreCounts::default();
    for message in messages {
        match store_message(&mut tx, message, on_duplicate).await? {
            Stored::Inserted => counts.inserted += 1,
            Stored::Updated => counts.updated += 1,
            Stored::Skipped => {}
        }
    }
    if let Some(checkpoint) = checkpoint {
        scan_state::save(&mut tx, checkpoint).await?;
    }
    tx.commit().await?;
    Ok(counts)
}

/// What happened to a message that was to be stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stored {
    Inserted,
    Updated,
    Skipped,
}

/// Store a message and its related rows.
pub(super) async fn store_message(
    conn: &mut SqliteConnection,
    message: &MessageRow,
    on_duplicate: OnDuplicate,
) -> sqlx::Result<Stored> {
    if insert_message(conn, message).await? {
        store_related(conn, message.id, &message.fields).await?;
        Ok(Stored::Inserted)
    } else if on_duplicate == OnDuplicate::Update {
        update_message(conn, message.id, &message.fields).await?;
        Ok(Stored::Updated)
    } else {
        Ok(Stored::Skipped)
    }
}

/// Insert a message without its related rows, unless it's already stored.
///
/// # Returns
///
/// - `sqlx::Result<bool>` - Whether the message was new.
async fn insert_message(
    conn: &mut SqliteConnection,
    message: &MessageRow,
) -> sqlx::Result<bool> {
    let result = sqlx::query(
        "INSERT INTO messages (
            id, channel_id, author_id, created_at, kind, is_bot, is_webhook,
            thread_id, reply_to_id, edited_at, deleted_at, content, char_count,
            word_count, attachment_count, embed_count, sticker_count,
            mention_count, has_link
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT (id) DO NOTHING",
    )
    .bind(to_db_id(message.id))
    .bind(to_db_id(message.channel_id))
    .bind(to_db_id(message.author_id))
    .bind(message.created_at.timestamp_millis())
    .bind(message.kind)
    .bind(message.is_bot)
    .bind(message.is_webhook)
    .bind(message.fields.thread_id.map(to_db_id))
    .bind(message.fields.reply_to_id.map(to_db_id))
    .bind(message.fields.edited_at.map(|t| t.timestamp_millis()))
    .bind(message.fields.deleted_at.map(|t| t.timestamp_millis()))
    .bind(message.fields.content.as_deref())
    .bind(message.fields.char_count)
    .bind(message.fields.word_count)
    .bind(message.fields.attachment_count)
    .bind(message.fields.embed_count)
    .bind(message.fields.sticker_count)
    .bind(message.fields.mention_count)
    .bind(message.fields.has_link)
    .execute(conn)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Update the collected optional fields of a stored fields.
///
/// The other fields never change after a message is sent. Does nothing if the
/// message isn't stored.
pub(super) async fn update_message(
    conn: &mut SqliteConnection,
    id: MessageId,
    fields: &MessageFields,
) -> sqlx::Result<()> {
    let result = sqlx::query(
        "UPDATE messages SET
            thread_id = COALESCE(?, thread_id),
            reply_to_id = COALESCE(?, reply_to_id),
            edited_at = COALESCE(?, edited_at),
            deleted_at = COALESCE(?, deleted_at),
            content = COALESCE(?, content),
            char_count = COALESCE(?, char_count),
            word_count = COALESCE(?, word_count),
            attachment_count = COALESCE(?, attachment_count),
            embed_count = COALESCE(?, embed_count),
            sticker_count = COALESCE(?, sticker_count),
            mention_count = COALESCE(?, mention_count),
            has_link = COALESCE(?, has_link)
        WHERE id = ?",
    )
    .bind(fields.thread_id.map(to_db_id))
    .bind(fields.reply_to_id.map(to_db_id))
    .bind(fields.edited_at.map(|t| t.timestamp_millis()))
    .bind(fields.deleted_at.map(|t| t.timestamp_millis()))
    .bind(fields.content.as_deref())
    .bind(fields.char_count)
    .bind(fields.word_count)
    .bind(fields.attachment_count)
    .bind(fields.embed_count)
    .bind(fields.sticker_count)
    .bind(fields.mention_count)
    .bind(fields.has_link)
    .bind(to_db_id(id))
    .execute(&mut *conn)
    .await?;
    if result.rows_affected() > 0 {
        store_related(conn, id, fields).await?;
    }
    Ok(())
}

/// Store a message's attachments, reactions, and emojis, replacing stored ones.
///
/// Those that aren't collected are left as they are.
async fn store_related(
    conn: &mut SqliteConnection,
    id: MessageId,
    fields: &MessageFields,
) -> sqlx::Result<()> {
    let id = to_db_id(id);

    if let Some(attachments) = &fields.attachments {
        sqlx::query("DELETE FROM message_attachments WHERE message_id = ?")
            .bind(id)
            .execute(&mut *conn)
            .await?;
        for attachment in attachments {
            sqlx::query(
                "INSERT INTO message_attachments
                    (id, message_id, content_type, size)
                VALUES (?, ?, ?, ?)",
            )
            .bind(to_db_id(attachment.id))
            .bind(id)
            .bind(attachment.content_type.as_deref())
            .bind(attachment.size)
            .execute(&mut *conn)
            .await?;
        }
    }

    for (delete, insert, counts) in [
        (
            "DELETE FROM message_reactions WHERE message_id = ?",
            "INSERT INTO message_reactions (message_id, emoji, emoji_name, count)
            VALUES (?, ?, ?, ?)",
            &fields.reactions,
        ),
        (
            "DELETE FROM message_emojis WHERE message_id = ?",
            "INSERT INTO message_emojis (message_id, emoji, emoji_name, count)
            VALUES (?, ?, ?, ?)",
            &fields.emojis,
        ),
    ] {
        let Some(counts) = counts else { continue };
        sqlx::query(delete).bind(id).execute(&mut *conn).await?;
        for count in counts {
            sqlx::query(insert)
                .bind(id)
                .bind(&count.emoji)
                .bind(count.name.as_deref())
                .bind(count.count)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}

/// Convert a Discord ID to how it's stored, since SQLite integers are signed.
pub(super) fn to_db_id(id: impl Into<u64>) -> i64 {
    id.into().cast_signed()
}

#[cfg(test)]
mod tests {
    use sqlx::Row;
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::db::guild_db;

    async fn test_db() -> (TempDir, SqlitePool) {
        let dir = tempdir().unwrap();
        let pool = guild_db::open(&dir.path().join("1.db")).await.unwrap();
        (dir, pool)
    }

    fn minimal(id: u64) -> MessageRow {
        MessageRow {
            id: MessageId::new(id),
            channel_id: ChannelId::new(2),
            author_id: UserId::new(3),
            created_at: "2026-01-01T00:00:00.123Z".parse().unwrap(),
            kind: 0,
            is_bot: false,
            is_webhook: false,
            fields: MessageFields::default(),
        }
    }

    /// A message where every column has a different value.
    fn full(id: u64) -> MessageRow {
        let emoji = |emoji: &str, name: Option<&str>, count| EmojiCount {
            emoji: emoji.into(),
            name: name.map(Into::into),
            count,
        };
        MessageRow {
            kind: 19,
            is_bot: true,
            fields: MessageFields {
                thread_id: Some(ChannelId::new(4)),
                reply_to_id: Some(MessageId::new(5)),
                edited_at: Some("2026-01-02T00:00:00Z".parse().unwrap()),
                deleted_at: Some("2026-01-03T00:00:00Z".parse().unwrap()),
                content: Some("hi 'there'; 👋".into()),
                char_count: Some(13),
                word_count: Some(6),
                attachment_count: Some(7),
                embed_count: Some(8),
                sticker_count: Some(9),
                mention_count: Some(10),
                has_link: Some(false),
                attachments: Some(vec![AttachmentRow {
                    id: AttachmentId::new(id + 1),
                    content_type: Some("image/png".into()),
                    size: 1024,
                }]),
                reactions: Some(vec![
                    emoji("👍", None, 2),
                    emoji("175928847299117063", Some("blob"), 1),
                ]),
                emojis: Some(vec![emoji("👋", None, 1)]),
            },
            ..minimal(id)
        }
    }

    async fn store(pool: &SqlitePool, messages: &[MessageRow]) -> usize {
        store_messages(pool, messages, OnDuplicate::Skip, None)
            .await
            .unwrap()
            .inserted
    }

    async fn update(pool: &SqlitePool, message: MessageRow) {
        let counts =
            store_messages(pool, &[message], OnDuplicate::Update, None)
                .await
                .unwrap();
        let expected = StoreCounts {
            inserted: 0,
            updated: 1,
        };
        assert_eq!(counts, expected);
    }

    /// Everything stored about messages, as text.
    async fn dump(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT json_array(id, channel_id, author_id, created_at, kind,
                is_bot, is_webhook, thread_id, reply_to_id, edited_at,
                deleted_at, content, char_count, word_count, attachment_count,
                embed_count, sticker_count, mention_count, has_link)
            FROM messages
            UNION ALL
            SELECT json_array('a', id, message_id, content_type, size)
            FROM message_attachments
            UNION ALL
            SELECT json_array('r', message_id, emoji, emoji_name, count)
            FROM message_reactions
            UNION ALL
            SELECT json_array('e', message_id, emoji, emoji_name, count)
            FROM message_emojis
            ORDER BY 1",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    async fn count(pool: &SqlitePool, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
    }

    #[tokio::test]
    async fn all_fields_are_stored() {
        const ID: u64 = 1234567890123456789;
        let (_dir, pool) = test_db().await;
        assert_eq!(store(&pool, &[full(ID)]).await, 1);

        let row = sqlx::query("SELECT * FROM messages")
            .fetch_one(&pool)
            .await
            .unwrap();
        for (column, expected) in [
            ("id", ID.cast_signed()),
            ("channel_id", 2),
            ("author_id", 3),
            ("created_at", 1_767_225_600_123),
            ("kind", 19),
            ("is_bot", 1),
            ("is_webhook", 0),
            ("thread_id", 4),
            ("reply_to_id", 5),
            ("edited_at", 1_767_312_000_000),
            ("deleted_at", 1_767_398_400_000),
            ("char_count", 13),
            ("word_count", 6),
            ("attachment_count", 7),
            ("embed_count", 8),
            ("sticker_count", 9),
            ("mention_count", 10),
            ("has_link", 0),
        ] {
            assert_eq!(row.get::<i64, _>(column), expected, "{column}");
        }
        assert_eq!(row.get::<String, _>("content"), "hi 'there'; 👋");

        let attachment: (i64, i64, String, i64) =
            sqlx::query_as("SELECT * FROM message_attachments")
                .fetch_one(&pool)
                .await
                .unwrap();
        let id = ID.cast_signed();
        assert_eq!(attachment, (id + 1, id, "image/png".into(), 1024));

        let reactions: Vec<(i64, String, Option<String>, i64)> =
            sqlx::query_as("SELECT * FROM message_reactions ORDER BY count")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            reactions,
            [
                (id, "175928847299117063".into(), Some("blob".into()), 1),
                (id, "👍".into(), None, 2),
            ]
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM message_emojis").await,
            1
        );
        pool.close().await;
    }

    #[tokio::test]
    async fn uncollected_fields_are_null() {
        let (_dir, pool) = test_db().await;
        store(&pool, &[minimal(1)]).await;

        let row = sqlx::query("SELECT * FROM messages")
            .fetch_one(&pool)
            .await
            .unwrap();
        for column in [
            "thread_id",
            "reply_to_id",
            "edited_at",
            "deleted_at",
            "content",
            "char_count",
            "word_count",
            "attachment_count",
            "embed_count",
            "sticker_count",
            "mention_count",
            "has_link",
        ] {
            assert!(
                row.try_get_raw(column).is_ok_and(|v| {
                    use sqlx::ValueRef;
                    v.is_null()
                }),
                "{column}"
            );
        }
        pool.close().await;
    }

    #[tokio::test]
    async fn messages_are_never_stored_twice() {
        let (_dir, pool) = test_db().await;
        let first = [full(100), full(200), full(100)];
        assert_eq!(store(&pool, &first).await, 2);
        let second = [full(200), full(300)];
        assert_eq!(store(&pool, &second).await, 1);

        assert_eq!(count(&pool, "SELECT COUNT(*) FROM messages").await, 3);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM message_reactions").await,
            6
        );
        pool.close().await;
    }

    #[test]
    fn rescan_follows_guild_config() {
        for (raw, expected) in [
            ("", OnDuplicate::Skip),
            ("update_on_rescan = false", OnDuplicate::Skip),
            ("update_on_rescan = true", OnDuplicate::Update),
        ] {
            let config = toml::from_str(raw).unwrap();
            assert_eq!(OnDuplicate::for_rescan(&config), expected);
        }
    }

    #[tokio::test]
    async fn skipping_leaves_stored_message_alone() {
        let (_dir, pool) = test_db().await;
        store(&pool, &[minimal(100)]).await;
        let before = dump(&pool).await;
        assert_eq!(store(&pool, &[full(100)]).await, 0);
        assert_eq!(dump(&pool).await, before);
        pool.close().await;
    }

    #[tokio::test]
    async fn updating_fills_newly_collected_fields() {
        let (_dir, pool) = test_db().await;
        let stored = MessageRow {
            kind: 19,
            is_bot: true,
            ..minimal(100)
        };
        store(&pool, &[stored]).await;
        update(&pool, full(100)).await;
        let updated = dump(&pool).await;
        pool.close().await;

        let (_dir, pool) = test_db().await;
        store(&pool, &[full(100)]).await;
        assert_eq!(updated, dump(&pool).await);
        pool.close().await;
    }

    #[tokio::test]
    async fn updating_keeps_fields_no_longer_collected() {
        let (_dir, pool) = test_db().await;
        store(&pool, &[full(100)]).await;
        let before = dump(&pool).await;
        update(&pool, minimal(100)).await;
        assert_eq!(dump(&pool).await, before);
        pool.close().await;
    }

    #[tokio::test]
    async fn updating_replaces_changed_values() {
        let (_dir, pool) = test_db().await;
        store(&pool, &[full(100), full(200)]).await;

        let mut edited = full(100);
        edited.fields.content = Some("edited".into());
        edited.fields.reactions.as_mut().unwrap()[0].count = 50;
        edited.fields.reactions.as_mut().unwrap().pop();
        edited.fields.emojis = Some(vec![]);
        update(&pool, edited.clone()).await;
        let updated = dump(&pool).await;
        pool.close().await;

        // the other message is untouched
        let (_dir, pool) = test_db().await;
        store(&pool, &[edited, full(200)]).await;
        assert_eq!(updated, dump(&pool).await);
        pool.close().await;
    }

    #[tokio::test]
    async fn updating_inserts_new_messages() {
        let (_dir, pool) = test_db().await;
        store(&pool, &[full(100)]).await;
        let counts = store_messages(
            &pool,
            &[full(100), full(200)],
            OnDuplicate::Update,
            None,
        )
        .await
        .unwrap();
        let expected = StoreCounts {
            inserted: 1,
            updated: 1,
        };
        assert_eq!(counts, expected);
        pool.close().await;
    }

    #[tokio::test]
    async fn failed_batch_stores_nothing() {
        let (_dir, pool) = test_db().await;
        let mut bad = full(200);
        // the same emoji can't be counted twice
        let emojis = bad.fields.emojis.as_mut().unwrap();
        emojis.push(emojis[0].clone());
        let result =
            store_messages(&pool, &[full(100), bad], OnDuplicate::Skip, None)
                .await;
        assert!(result.is_err());
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM messages").await, 0);
        pool.close().await;
    }

    #[tokio::test]
    async fn deleting_a_message_deletes_related_rows() {
        let (_dir, pool) = test_db().await;
        store(&pool, &[full(100)]).await;
        sqlx::query("DELETE FROM messages")
            .execute(&pool)
            .await
            .unwrap();
        let left = count(
            &pool,
            "SELECT (SELECT COUNT(*) FROM message_attachments)
                + (SELECT COUNT(*) FROM message_reactions)
                + (SELECT COUNT(*) FROM message_emojis)",
        )
        .await;
        assert_eq!(left, 0);
        pool.close().await;
    }
}
