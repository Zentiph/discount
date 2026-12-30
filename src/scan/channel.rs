//! Scans the messages of a single channel or thread.

use chrono::{DateTime, Utc};
use std::collections::HashSet;

use serenity::all::{
    ChannelId, Message, MessageId, MessageReaction, RoleId, User, UserId,
};
use sqlx::SqlitePool;
use tracing::info;

use crate::{
    bot::convert,
    config::guild_config::GuildConfig,
    db::{
        messages::{
            OnDuplicate, ReactorRow, StoreCounts, is_stored, store_messages,
        },
        scan_state::Checkpoint,
    },
    extract::{emoji_key, extract},
    filters::{Location, should_log},
    scan::intervals::Intervals,
};

/// The most messages Discord returns at once.
pub const PAGE_SIZE: u8 = 100;

/// How many pages to log progress after.
const PROGRESS_INTERVAL: usize = 10;

/// A reason a channel couldn't be scanned.
///
/// # Variants
///
/// - `NoAccess` - The bot isn't allowed to read it, or it no longer exists.
/// - `Discord` - A request to Discord failed.
/// - `Database` - The database couldn't be written to.
/// - `Config` - The guild's config couldn't be applied.
#[derive(thiserror::Error, Debug)]
pub enum ScanError {
    #[error("no access")]
    NoAccess,
    #[error("Discord request failed: {0}")]
    Discord(Box<serenity::Error>),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    Config(String),
}

/// Where a scan gets its data from.
pub trait History: Sync {
    /// Get up to `PAGE_SIZE` messages, being the ones that come right after an ID.
    fn messages_after(
        &self,
        channel: ChannelId,
        after: MessageId,
    ) -> impl Future<Output = Result<Vec<Message>, ScanError>> + Send;

    /// Get the current roles of a user. Those who left have none.
    fn roles(
        &self,
        user: UserId,
    ) -> impl Future<Output = Result<Vec<RoleId>, ScanError>> + Send;

    /// Get everyone who added a reaction to a message.
    fn reactors(
        &self,
        channel: ChannelId,
        message: MessageId,
        reaction: &MessageReaction,
    ) -> impl Future<Output = Result<Vec<User>, ScanError>> + Send;
}

/// A channel or thread to scan.
///
/// # Fields
///
/// - `id` (`ChannelId`) - The channel or thread.
/// - `name` (`String`) - Its name.
/// - `location` (`Location`) - Where it is.
/// - `last_message` (`Option<MessageId>`) - The newest message in it, if known.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Target {
    pub id: ChannelId,
    pub name: String,
    pub location: Location,
    pub last_message: Option<MessageId>,
}

/// Settings that are the same for a guild's entire scan.
///
/// # Fields
///
/// - `pool` (`SqlitePool`) - The guild's database.
/// - `config` (`&GuildConfig`) - The guild's config.
/// - `intervals` (`Intervals`) - The messages to scan.
/// - `on_duplicate` (`OnDuplicate`) - What to do with messages that are already stored.
/// - `now` (`DateTime<Utc>`) - The time to resolve relative times with.
#[derive(Debug)]
pub struct ScanSettings<'a> {
    pub pool: SqlitePool,
    pub config: &'a GuildConfig,
    pub intervals: Intervals,
    pub on_duplicate: OnDuplicate,
    pub now: DateTime<Utc>,
}

/// Store the messages of a channel, from oldest to newest.
///
/// Progress is saved with every page, so an interrupted scan can continue.
///
/// # Arguments
///
/// - `history` (`&impl History`) - Where to get messages from.
/// - `settings` (`&ScanSettings`) - The settings of the scan.
/// - `target` (`&Target`) - The channel.
/// - `scanned_through` (`Option<MessageId>`) - The last message handled by earlier scans.
///
/// # Returns
///
/// - `Result<StoreCounts, ScanError>` - How many messages were stored.
///
/// # Errors
///
/// * If messages cannot be read or stored. What's already stored is kept.
pub async fn scan_channel(
    history: &impl History,
    settings: &ScanSettings<'_>,
    target: &Target,
    scanned_through: Option<MessageId>,
) -> Result<StoreCounts, ScanError> {
    let config = settings.config;
    // messages from history don't come with their author's roles
    let needs_roles = !config.active_list().roles.is_empty();
    let mut counts = StoreCounts::default();
    let mut through = scanned_through.map_or(0, MessageId::get);
    let mut pages = 0;

    while let Some((after, interval_end)) = settings.intervals.next(through) {
        if target.last_message.is_some_and(|last| last.get() <= after) {
            break;
        }
        // an ID can't be 0, and none are that low
        let after = MessageId::new(after.max(1));
        let page = history.messages_after(target.id, after).await?;
        let Some(newest) = page.iter().map(|message| message.id.get()).max()
        else {
            break;
        };

        let mut rows = Vec::new();
        for message in &page {
            let mut info =
                convert::message_info(message, target.location.clone());
            if needs_roles {
                info.author_roles = history.roles(message.author.id).await?;
            }
            if should_log(&info, config, settings.now)
                .map_err(ScanError::Config)?
            {
                let mut row = extract(message, &info.location, config);
                // reactions take extra requests, so avoid needless ones
                if let Some(reactors) = &mut row.fields.reactors
                    && !message.reactions.is_empty()
                    && (settings.on_duplicate == OnDuplicate::Update
                        || !is_stored(&settings.pool, message.id).await?)
                {
                    *reactors =
                        find_reactors(history, target.id, message, config)
                            .await?;
                }
                rows.push(row);
            }
        }

        // what comes after the interval may be wanted later, if its end moves
        through = newest.min(interval_end);
        let checkpoint = Checkpoint {
            channel: target.id,
            through: MessageId::new(through),
        };
        let stored = store_messages(
            &settings.pool,
            &rows,
            settings.on_duplicate,
            Some(checkpoint),
        )
        .await?;
        counts += stored;

        pages += 1;
        if pages % PROGRESS_INTERVAL == 0 {
            info!(
                "Still scanning '{}': {pages} pages read, {} new messages",
                target.name, counts.inserted
            );
        }
        if page.len() < usize::from(PAGE_SIZE) {
            break;
        }
    }
    Ok(counts)
}

/// Get everyone who reacted to a message, except for blocked users.
async fn find_reactors(
    history: &impl History,
    channel: ChannelId,
    message: &Message,
    config: &GuildConfig,
) -> Result<Vec<ReactorRow>, ScanError> {
    let mut rows = Vec::new();
    for reaction in &message.reactions {
        let (emoji, _) = emoji_key(&reaction.reaction_type);
        let mut seen = HashSet::new();
        for user in history.reactors(channel, message.id, reaction).await? {
            if seen.insert(user.id) && !config.blocks_user(user.id) {
                rows.push(ReactorRow {
                    emoji: emoji.clone(),
                    user: convert::user_row(&user, None),
                });
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::{
        db::{guild_db, scan_state::begin_scan},
        filters::ChannelKind,
    };

    const CHANNEL: ChannelId = ChannelId::new(10);

    /// A channel with messages in memory.
    #[derive(Default)]
    struct FakeHistory {
        ids: Vec<u64>,
        /// The `after` of every request.
        requests: Mutex<Vec<u64>>,
        /// Fail requests after this many.
        fail_after: Option<usize>,
        /// Messages with a reaction by users 7 and 8.
        reacted: Vec<u64>,
        /// The messages that reactors were requested for.
        reactor_requests: Mutex<Vec<u64>>,
    }
    impl History for FakeHistory {
        async fn messages_after(
            &self,
            channel: ChannelId,
            after: MessageId,
        ) -> Result<Vec<Message>, ScanError> {
            assert_eq!(channel, CHANNEL);
            let mut requests = self.requests.lock().unwrap();
            if self.fail_after.is_some_and(|max| requests.len() >= max) {
                return Err(ScanError::NoAccess);
            }
            requests.push(after.get());

            let mut ids: Vec<_> = self.ids.clone();
            ids.retain(|id| *id > after.get());
            ids.sort_unstable();
            ids.truncate(PAGE_SIZE.into());
            // Discord returns the newest first
            Ok(ids
                .into_iter()
                .rev()
                .map(|id| message(id, self.reacted.contains(&id)))
                .collect())
        }

        async fn roles(&self, user: UserId) -> Result<Vec<RoleId>, ScanError> {
            Ok(vec![RoleId::new(user.get() + 1000)])
        }

        async fn reactors(
            &self,
            _channel: ChannelId,
            message: MessageId,
            _reaction: &MessageReaction,
        ) -> Result<Vec<User>, ScanError> {
            self.reactor_requests.lock().unwrap().push(message.get());
            Ok([7, 8]
                .map(|id| {
                    serde_json::from_value(json!({
                        "id": id.to_string(),
                        "username": "reactor",
                        "discriminator": "0",
                        "avatar": null,
                    }))
                    .unwrap()
                })
                .into())
        }
    }

    /// A message by user 1 if its ID is odd, or user 2 if it's even.
    fn message(id: u64, has_reaction: bool) -> Message {
        let reaction = json!({
            "count": 2,
            "count_details": {"burst": 0, "normal": 2},
            "me": false,
            "me_burst": false,
            "burst_colors": [],
            "emoji": {"id": null, "name": "👍"},
        });
        let reactions = if has_reaction { vec![reaction] } else { vec![] };
        serde_json::from_value(json!({
            "id": id.to_string(),
            "channel_id": "10",
            "author": {
                "id": (2 - id % 2).to_string(),
                "username": "someone",
                "discriminator": "0",
                "avatar": null,
            },
            "content": "hello",
            "timestamp": MessageId::new(id).created_at().to_rfc3339(),
            "edited_timestamp": null,
            "tts": false,
            "mention_everyone": false,
            "mentions": [],
            "mention_roles": [],
            "attachments": [],
            "embeds": [],
            "reactions": reactions,
            "pinned": false,
            "type": 0,
        }))
        .unwrap()
    }

    fn target(last_message: Option<u64>) -> Target {
        Target {
            id: CHANNEL,
            name: "general".into(),
            location: Location {
                channel: CHANNEL,
                kind: ChannelKind::Text,
                nsfw: false,
                category: None,
                thread: None,
            },
            last_message: last_message.map(MessageId::new),
        }
    }

    async fn settings<'a>(
        config: &'a GuildConfig,
        now: &str,
    ) -> (TempDir, ScanSettings<'a>) {
        let dir = tempdir().unwrap();
        let now = now.parse().unwrap();
        let settings = ScanSettings {
            pool: guild_db::open(&dir.path().join("1.db")).await.unwrap(),
            config,
            intervals: Intervals::new(config, now).unwrap(),
            on_duplicate: OnDuplicate::Skip,
            now,
        };
        (dir, settings)
    }

    async fn stored(settings: &ScanSettings<'_>) -> Vec<u64> {
        let ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM messages ORDER BY id")
                .fetch_all(&settings.pool)
                .await
                .unwrap();
        ids.into_iter().map(i64::cast_unsigned).collect()
    }

    async fn progress(settings: &ScanSettings<'_>) -> Option<MessageId> {
        sqlx::query("UPDATE meta SET scan_settings = ''")
            .execute(&settings.pool)
            .await
            .unwrap();
        let progress = begin_scan(&settings.pool, "", false).await.unwrap();
        progress.get(&CHANNEL).copied()
    }

    /// An ID made at a time.
    fn id(time: &str) -> u64 {
        let time: DateTime<Utc> = time.parse().unwrap();
        ((time.timestamp_millis() - 1_420_070_400_000) as u64) << 22
    }

    const NOW: &str = "2026-06-15T00:00:00Z";

    #[tokio::test]
    async fn every_page_is_stored() {
        let config = GuildConfig::default();
        let (_dir, settings) = settings(&config, NOW).await;
        let history = FakeHistory {
            ids: (1001..=1250).collect(),
            ..Default::default()
        };
        let counts = scan_channel(&history, &settings, &target(None), None)
            .await
            .unwrap();
        assert_eq!(counts.inserted, 250);
        assert_eq!(stored(&settings).await, history.ids);
        assert_eq!(*history.requests.lock().unwrap(), [1, 1100, 1200]);
        assert_eq!(progress(&settings).await, Some(MessageId::new(1250)));
        settings.pool.close().await;
    }

    #[tokio::test]
    async fn interrupted_scan_continues() {
        let config = GuildConfig::default();
        let (_dir, settings) = settings(&config, NOW).await;
        let mut history = FakeHistory {
            ids: (1001..=1250).collect(),
            fail_after: Some(1),
            ..Default::default()
        };
        let target = target(Some(1250));
        let result = scan_channel(&history, &settings, &target, None).await;
        assert!(matches!(result, Err(ScanError::NoAccess)));
        assert_eq!(stored(&settings).await.len(), 100);

        history.fail_after = None;
        let through = progress(&settings).await;
        assert_eq!(through, Some(MessageId::new(1100)));
        scan_channel(&history, &settings, &target, through)
            .await
            .unwrap();
        assert_eq!(stored(&settings).await, history.ids);
        assert_eq!(*history.requests.lock().unwrap(), [1, 1100, 1200]);

        // nothing new, so nothing to request
        let through = progress(&settings).await;
        scan_channel(&history, &settings, &target, through)
            .await
            .unwrap();
        assert_eq!(history.requests.lock().unwrap().len(), 3);
        settings.pool.close().await;
    }

    #[tokio::test]
    async fn only_time_ranges_are_requested() {
        let config: GuildConfig = toml::from_str(
            r#"
            [[time_ranges]]
            name = "january"
            start = "2026-01-01"
            end = "2026-01-31"
            [[time_ranges]]
            name = "until last week"
            start = "2026-03-01"
            end = "-7d"
            "#,
        )
        .unwrap();
        let (_dir, mut settings) = settings(&config, NOW).await;
        let before = id("2025-12-31T23:59:59Z");
        let january = id("2026-01-15T00:00:00Z");
        let february = id("2026-02-01T00:00:00Z");
        let march = id("2026-03-01T00:00:00Z");
        let recent = id("2026-06-10T00:00:00Z");
        // enough in the gap for more than a page
        let mut ids = vec![before, january, march, recent];
        ids.extend(february..february + 150);
        let history = FakeHistory {
            ids,
            ..Default::default()
        };

        let target = target(Some(recent));
        scan_channel(&history, &settings, &target, None)
            .await
            .unwrap();
        assert_eq!(stored(&settings).await, [january, march]);
        assert_eq!(history.requests.lock().unwrap().len(), 2);

        // a week later, the recent message is in the range too
        settings.now = "2026-06-22T00:00:00Z".parse().unwrap();
        settings.intervals = Intervals::new(&config, settings.now).unwrap();
        let through = progress(&settings).await;
        scan_channel(&history, &settings, &target, through)
            .await
            .unwrap();
        assert_eq!(stored(&settings).await, [january, march, recent]);
        settings.pool.close().await;
    }

    #[tokio::test]
    async fn roles_are_looked_up_for_lists() {
        let config: GuildConfig =
            toml::from_str("[blacklist]\nroles = [1001]").unwrap();
        let (_dir, settings) = settings(&config, NOW).await;
        let history = FakeHistory {
            ids: (2001..=2004).collect(),
            ..Default::default()
        };
        scan_channel(&history, &settings, &target(None), None)
            .await
            .unwrap();
        assert_eq!(stored(&settings).await, [2002, 2004]);
        // skipped messages count as handled
        assert_eq!(progress(&settings).await, Some(MessageId::new(2004)));
        settings.pool.close().await;
    }

    #[tokio::test]
    async fn reactors_are_requested_when_needed() {
        let mut config: GuildConfig = toml::from_str(
            "[blacklist]\nusers = [8]\n[fields]\ninclude_reactors = true",
        )
        .unwrap();
        let history = FakeHistory {
            ids: vec![2001, 2002, 2003],
            reacted: vec![2001, 2003],
            ..Default::default()
        };
        {
            let (_dir, mut settings) = settings(&config, NOW).await;
            let requests = || history.reactor_requests.lock().unwrap().clone();
            let scan = async |settings: &ScanSettings<'_>| {
                scan_channel(&history, settings, &target(None), None)
                    .await
                    .unwrap();
            };
            scan(&settings).await;
            let rows: Vec<(i64, String, i64)> =
                sqlx::query_as("SELECT * FROM message_reactors")
                    .fetch_all(&settings.pool)
                    .await
                    .unwrap();
            // user 8 is blocked
            let expected = [(2001, "👍".into(), 7), (2003, "👍".into(), 7)];
            assert_eq!(rows, expected);
            assert_eq!(requests(), [2003, 2001]);

            // not for messages that will be skipped
            scan(&settings).await;
            assert_eq!(requests().len(), 2);
            settings.on_duplicate = OnDuplicate::Update;
            scan(&settings).await;
            assert_eq!(requests().len(), 4);
            settings.pool.close().await;
        }

        config.fields.include_reactors = false;
        let (_dir, settings) = settings(&config, NOW).await;
        scan_channel(&history, &settings, &target(None), None)
            .await
            .unwrap();
        assert_eq!(history.reactor_requests.lock().unwrap().len(), 4);
        settings.pool.close().await;
    }

    #[tokio::test]
    async fn empty_channel() {
        let config = GuildConfig::default();
        let (_dir, settings) = settings(&config, NOW).await;
        let history = FakeHistory::default();
        let counts = scan_channel(&history, &settings, &target(None), None)
            .await
            .unwrap();
        assert_eq!(counts, StoreCounts::default());
        settings.pool.close().await;
    }
}
