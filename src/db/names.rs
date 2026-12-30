//! Storing the names of users, channels, and guilds.

use chrono::{DateTime, Utc};
use serenity::all::{ChannelId, MessageId, UserId};
use sqlx::{SqliteConnection, SqlitePool};

use crate::db::messages::to_db_id;

/// A user as stored in a guild's database.
///
/// # Fields
///
/// - `id` (`UserId`) - The user's ID.
/// - `username` (`String`) - Their unique name.
/// - `global_name` (`Option<String>`) - Their display name, if they have one.
/// - `is_bot` (`bool`) - Whether they're a bot.
/// - `avatar` (`Option<String>`) - The hash of their avatar.
/// - `member` (`Option<MemberRow>`) - How they appear in the guild, if known.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UserRow {
    pub id: UserId,
    pub username: String,
    pub global_name: Option<String>,
    pub is_bot: bool,
    pub avatar: Option<String>,
    pub member: Option<MemberRow>,
}

/// How a user appears in a guild.
///
/// # Fields
///
/// - `nickname` (`Option<String>`) - Their name in the guild, if it's changed.
/// - `avatar` (`Option<String>`) - The hash of their avatar in the guild, if it's changed.
/// - `joined_at` (`Option<DateTime<Utc>>`) - When they joined.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct MemberRow {
    pub nickname: Option<String>,
    pub avatar: Option<String>,
    pub joined_at: Option<DateTime<Utc>>,
}

/// A channel, category, or thread as stored in a guild's database.
///
/// # Fields
///
/// - `id` (`ChannelId`) - The channel's ID.
/// - `name` (`String`) - Its name.
/// - `kind` (`&'static str`) - Its kind, as listed in the `channels` table.
/// - `parent` (`Option<ChannelId>`) - The category of a channel, or the channel of a thread.
/// - `nsfw` (`bool`) - Whether it's age-restricted.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ChannelRow {
    pub id: ChannelId,
    pub name: String,
    pub kind: &'static str,
    pub parent: Option<ChannelId>,
    pub nsfw: bool,
}

/// Store a user seen on a message, updating what may have changed.
///
/// Does nothing if the message isn't stored.
pub(super) async fn store_user(
    conn: &mut SqliteConnection,
    user: &UserRow,
    seen_on: MessageId,
) -> sqlx::Result<()> {
    let member = user.member.as_ref();
    sqlx::query(
        "INSERT INTO users (
            id, username, global_name, is_bot, avatar, nickname, member_avatar,
            joined_at, member_checked_at, first_seen_at, last_seen_at
        )
        SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, created_at, created_at
        FROM messages WHERE id = ?
        ON CONFLICT (id) DO UPDATE SET
            username = excluded.username,
            global_name = excluded.global_name,
            is_bot = excluded.is_bot,
            avatar = excluded.avatar,
            nickname = IIF(excluded.member_checked_at IS NULL,
                nickname, excluded.nickname),
            member_avatar = IIF(excluded.member_checked_at IS NULL,
                member_avatar, excluded.member_avatar),
            joined_at = COALESCE(excluded.joined_at, joined_at),
            member_checked_at =
                COALESCE(excluded.member_checked_at, member_checked_at),
            first_seen_at = MIN(first_seen_at, excluded.first_seen_at),
            last_seen_at = MAX(last_seen_at, excluded.last_seen_at)",
    )
    .bind(to_db_id(user.id))
    .bind(&user.username)
    .bind(user.global_name.as_deref())
    .bind(user.is_bot)
    .bind(user.avatar.as_deref())
    .bind(member.and_then(|member| member.nickname.as_deref()))
    .bind(member.and_then(|member| member.avatar.as_deref()))
    .bind(member.and_then(|member| Some(member.joined_at?.timestamp_millis())))
    .bind(member.map(|_| Utc::now().timestamp_millis()))
    .bind(to_db_id(seen_on))
    .execute(conn)
    .await?;
    Ok(())
}

/// Store a channel, or update it if it's already stored.
pub(super) async fn store_channel(
    conn: &mut SqliteConnection,
    channel: &ChannelRow,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO channels (id, name, kind, parent_id, nsfw)
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT (id) DO UPDATE SET
            name = excluded.name,
            kind = excluded.kind,
            parent_id = excluded.parent_id,
            nsfw = excluded.nsfw",
    )
    .bind(to_db_id(channel.id))
    .bind(&channel.name)
    .bind(channel.kind)
    .bind(channel.parent.map(to_db_id))
    .bind(channel.nsfw)
    .execute(conn)
    .await?;
    Ok(())
}

/// Store the guild's own name and icon.
pub(super) async fn store_guild(
    conn: &mut SqliteConnection,
    name: &str,
    icon: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE meta SET guild_name = ?, guild_icon = ?")
        .bind(name)
        .bind(icon)
        .execute(conn)
        .await?;
    Ok(())
}

/// Get the stored users to look up in the guild.
///
/// # Arguments
///
/// - `pool` (`&SqlitePool`) - The guild's database.
/// - `all` (`bool`) - Whether to include those that were looked up before.
///
/// # Returns
///
/// - `sqlx::Result<Vec<UserId>>` - The users.
///
/// # Errors
///
/// * If the database cannot be read.
pub async fn users_to_check(
    pool: &SqlitePool,
    all: bool,
) -> sqlx::Result<Vec<UserId>> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM users
        WHERE id > 0 AND (? OR member_checked_at IS NULL)
        ORDER BY id",
    )
    .bind(all)
    .fetch_all(pool)
    .await?;
    Ok(ids
        .into_iter()
        .map(|id| UserId::new(id.cast_unsigned()))
        .collect())
}

/// Save how a user appears in the guild.
///
/// # Arguments
///
/// - `pool` (`&SqlitePool`) - The guild's database.
/// - `user` (`UserId`) - The user.
/// - `member` (`Option<&MemberRow>`) - How they appear, or `None` if they left. What's already stored is kept in that case.
///
/// # Errors
///
/// * If the database cannot be written to.
pub async fn save_member(
    pool: &SqlitePool,
    user: UserId,
    member: Option<&MemberRow>,
) -> sqlx::Result<()> {
    let now = Utc::now().timestamp_millis();
    let query = match member {
        Some(member) => sqlx::query(
            "UPDATE users SET nickname = ?, member_avatar = ?, joined_at = ?,
                member_checked_at = ?
            WHERE id = ?",
        )
        .bind(member.nickname.as_deref())
        .bind(member.avatar.as_deref())
        .bind(member.joined_at.map(|t| t.timestamp_millis())),
        None => {
            sqlx::query("UPDATE users SET member_checked_at = ? WHERE id = ?")
        }
    };
    query.bind(now).bind(to_db_id(user)).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::db::guild_db;

    async fn test_db() -> (TempDir, SqlitePool) {
        let dir = tempdir().unwrap();
        let pool = guild_db::open(&dir.path().join("1.db")).await.unwrap();
        // two messages, sent at 100 and 200
        sqlx::query(
            "INSERT INTO messages
                (id, channel_id, author_id, created_at, kind, is_bot, is_webhook)
            VALUES (1, 1, 1, 100, 0, 0, 0), (2, 1, 1, 200, 0, 0, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        (dir, pool)
    }

    fn user(name: &str, member: Option<MemberRow>) -> UserRow {
        UserRow {
            id: UserId::new(5),
            username: name.into(),
            global_name: Some("Display".into()),
            is_bot: false,
            avatar: Some("a_hash".into()),
            member,
        }
    }

    fn member(nickname: Option<&str>) -> MemberRow {
        MemberRow {
            nickname: nickname.map(Into::into),
            avatar: None,
            joined_at: DateTime::from_timestamp_millis(50),
        }
    }

    async fn store(pool: &SqlitePool, user: UserRow, message: u64) {
        let mut conn = pool.acquire().await.unwrap();
        store_user(&mut conn, &user, MessageId::new(message))
            .await
            .unwrap();
    }

    async fn dump(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT json_array(id, username, global_name, is_bot, avatar,
                nickname, joined_at, first_seen_at, last_seen_at) FROM users",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn users_are_kept_up_to_date() {
        let (_dir, pool) = test_db().await;
        store(&pool, user("old", Some(member(Some("nick")))), 2).await;
        // history doesn't come with nicknames, so the known one is kept
        store(&pool, user("new", None), 1).await;
        let expected = r#"[5,"new","Display",0,"a_hash","nick",50,100,200]"#;
        assert_eq!(dump(&pool).await, [expected]);

        // but a removed one is
        store(&pool, user("new", Some(member(None))), 1).await;
        let expected = r#"[5,"new","Display",0,"a_hash",null,50,100,200]"#;
        assert_eq!(dump(&pool).await, [expected]);
        pool.close().await;
    }

    #[tokio::test]
    async fn users_on_messages_not_stored_are_ignored() {
        let (_dir, pool) = test_db().await;
        store(&pool, user("a", None), 99).await;
        assert!(dump(&pool).await.is_empty());
        pool.close().await;
    }

    #[tokio::test]
    async fn members_are_checked_once() {
        let (_dir, pool) = test_db().await;
        let id = UserId::new(5);
        store(&pool, user("a", None), 1).await;
        assert_eq!(users_to_check(&pool, false).await.unwrap(), [id]);

        save_member(&pool, id, Some(&member(Some("nick"))))
            .await
            .unwrap();
        assert!(users_to_check(&pool, false).await.unwrap().is_empty());
        assert_eq!(users_to_check(&pool, true).await.unwrap(), [id]);

        // leaving doesn't forget the nickname
        save_member(&pool, id, None).await.unwrap();
        assert!(dump(&pool).await[0].contains("nick"));
        pool.close().await;
    }

    #[tokio::test]
    async fn channels_and_guild_are_updated() {
        let (_dir, pool) = test_db().await;
        let mut conn = pool.acquire().await.unwrap();
        let mut channel = ChannelRow {
            id: ChannelId::new(7),
            name: "old".into(),
            kind: "text",
            parent: None,
            nsfw: false,
        };
        store_channel(&mut conn, &channel).await.unwrap();
        channel.name = "new".into();
        channel.parent = Some(ChannelId::new(8));
        store_channel(&mut conn, &channel).await.unwrap();
        store_guild(&mut conn, "Friends", Some("icon"))
            .await
            .unwrap();
        drop(conn);

        let channels: Vec<(i64, String, String, i64, bool)> =
            sqlx::query_as("SELECT * FROM channels")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(channels, [(7, "new".into(), "text".into(), 8, false)]);
        let guild: (String, String) =
            sqlx::query_as("SELECT guild_name, guild_icon FROM meta")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(guild, ("Friends".into(), "icon".into()));
        pool.close().await;
    }
}
