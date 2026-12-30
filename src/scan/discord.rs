//! Reads channels and messages from Discord.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use chrono::SecondsFormat;
use serenity::{
    all::{
        ChannelId, Guild, GuildChannel, GuildId, Http, HttpError, LightMethod,
        Member, Message, MessageId, MessagePagination, MessageReaction,
        Permissions, RoleId, Route, ThreadsData, User, UserId,
    },
    http::Request,
};
use tokio::{sync::Mutex, time::sleep};
use tracing::warn;

use crate::{
    bot::convert,
    config::guild_config::GuildConfig,
    db::names::ChannelRow,
    filters::{ChannelKind, allows_location, allows_threads_in},
    scan::{
        channel::{History, PAGE_SIZE, ScanError, Target},
        intervals::Intervals,
    },
    structure::channel_row,
};

/// How often to try a request that fails for a reason that may go away.
const ATTEMPTS: u32 = 3;

/// How long to wait after the first failed attempt.
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// The channels of a guild to scan.
///
/// # Fields
///
/// - `targets` (`Vec<Target>`) - The channels and threads to scan.
/// - `threads` (`Vec<ChannelRow>`) - The names of the threads in `targets`.
/// - `skipped` (`Vec<String>`) - Names of channels that should be scanned, but can't be, and why.
#[derive(Default, Debug)]
pub struct Targets {
    pub targets: Vec<Target>,
    pub threads: Vec<ChannelRow>,
    pub skipped: Vec<String>,
}

/// Reads a guild's history from Discord.
#[derive(Debug)]
pub struct DiscordHistory {
    http: Arc<Http>,
    guild: GuildId,
    /// Roles that were already looked up.
    roles: Mutex<HashMap<UserId, Vec<RoleId>>>,
}
impl DiscordHistory {
    /// Create a new `DiscordHistory`.
    ///
    /// # Arguments
    ///
    /// - `http` (`Arc<Http>`) - The client to make requests with.
    /// - `guild` (`GuildId`) - The guild.
    ///
    /// # Returns
    ///
    /// - `Self` - The history.
    pub fn new(http: Arc<Http>, guild: GuildId) -> Self {
        Self {
            http,
            guild,
            roles: Mutex::default(),
        }
    }

    /// Find every channel and thread to scan.
    ///
    /// # Arguments
    ///
    /// - `guild` (`&Guild`) - The guild.
    /// - `bot` (`UserId`) - The bot's user.
    /// - `config` (`&GuildConfig`) - The guild's config.
    /// - `intervals` (`&Intervals`) - The messages to scan.
    ///
    /// # Returns
    ///
    /// - `Result<Targets, ScanError>` - What to scan.
    ///
    /// # Errors
    ///
    /// * If the bot's permissions or active threads cannot be read.
    pub async fn find_targets(
        &self,
        guild: &Guild,
        bot: UserId,
        config: &GuildConfig,
        intervals: &Intervals,
    ) -> Result<Targets, ScanError> {
        let member = match guild.members.get(&bot) {
            Some(member) => member.clone(),
            None => retry(|| self.http.get_member(self.guild, bot)).await?,
        };

        let mut found = Targets::default();
        let mut thread_parents = HashSet::new();
        let mut threads = Vec::new();
        let mut channels: Vec<_> = guild.channels.values().collect();
        channels.sort_unstable_by_key(|channel| channel.id);
        for channel in channels {
            let Some(location) = convert::location(channel, &guild.channels)
            else {
                continue; // a category
            };
            // forums only have messages inside of their posts
            let scan_itself = location.kind != ChannelKind::Forum
                && allows_location(&location, config);
            let scan_threads = allows_threads_in(&location, config);
            if !scan_itself && !scan_threads {
                continue;
            }
            // without this, some are returned as empty instead of as an error
            if !can_read(guild, channel, &member, location.kind) {
                found.skipped.push(format!("#{} (no access)", channel.name));
                continue;
            }
            if scan_threads {
                thread_parents.insert(channel.id);
                match self
                    .archived_threads(channel.id, &location.kind, intervals)
                    .await
                {
                    Ok(archived) => threads.extend(archived),
                    Err(e) => found
                        .skipped
                        .push(format!("threads in #{} ({e})", channel.name)),
                }
            }
            if scan_itself {
                found.targets.push(Target {
                    id: channel.id,
                    name: channel.name.clone(),
                    location,
                    last_message: channel.last_message_id,
                });
            }
        }

        if !thread_parents.is_empty() {
            let active =
                retry(|| self.http.get_guild_active_threads(self.guild))
                    .await?;
            threads.extend(active.threads.into_iter().filter(|thread| {
                thread
                    .parent_id
                    .is_some_and(|parent| thread_parents.contains(&parent))
            }));
        }
        // a thread can be in both lists if it changes in between
        let mut seen = HashSet::new();
        for thread in threads {
            if seen.insert(thread.id)
                && let Some(location) =
                    convert::location(&thread, &guild.channels)
                && allows_location(&location, config)
            {
                found.threads.extend(channel_row(
                    &thread,
                    &guild.channels,
                    config,
                ));
                found.targets.push(Target {
                    id: thread.id,
                    name: thread.name,
                    location,
                    last_message: thread.last_message_id,
                });
            }
        }
        Ok(found)
    }

    /// Look up a member of the guild.
    ///
    /// # Arguments
    ///
    /// - `user` (`UserId`) - The user.
    ///
    /// # Returns
    ///
    /// - `Result<Option<Member>, ScanError>` - The member, or `None` if they left or never were one, like webhooks.
    ///
    /// # Errors
    ///
    /// * If the request fails.
    pub async fn member(
        &self,
        user: UserId,
    ) -> Result<Option<Member>, ScanError> {
        match retry(|| self.http.get_member(self.guild, user)).await {
            Ok(member) => Ok(Some(member)),
            Err(ScanError::NoAccess) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Get the archived threads of a channel that may have wanted messages.
    async fn archived_threads(
        &self,
        channel: ChannelId,
        kind: &ChannelKind,
        intervals: &Intervals,
    ) -> Result<Vec<GuildChannel>, ScanError> {
        let by_time = |thread: &GuildChannel| {
            let metadata = thread.thread_metadata?;
            metadata
                .archive_timestamp
                // ends in "Z", since a "+" would need to be escaped in a URL
                .map(|time| time.to_rfc3339_opts(SecondsFormat::Micros, true))
        };
        let by_id = |thread: &GuildChannel| Some(thread.id.to_string());

        let public = Route::ChannelArchivedPublicThreads {
            channel_id: channel,
        };
        let mut threads = self.thread_pages(public, by_time, intervals).await?;

        // only text channels can have private threads
        if *kind == ChannelKind::Text {
            let private = Route::ChannelArchivedPrivateThreads {
                channel_id: channel,
            };
            let joined = Route::ChannelJoinedPrivateThreads {
                channel_id: channel,
            };
            let result = self.thread_pages(private, by_time, intervals).await;
            threads.extend(match result {
                // seeing all of them requires managing threads
                Err(ScanError::NoAccess) => {
                    self.thread_pages(joined, by_id, intervals).await?
                }
                result => result?,
            });
        }
        Ok(threads)
    }

    /// Get every page of a list of archived threads, newest first.
    ///
    /// Serenity's own methods can't get more than one page, since they only
    /// accept an ID where Discord wants a time.
    async fn thread_pages(
        &self,
        route: Route<'_>,
        cursor: impl Fn(&GuildChannel) -> Option<String>,
        intervals: &Intervals,
    ) -> Result<Vec<GuildChannel>, ScanError> {
        let mut threads = Vec::new();
        let mut before = None;
        loop {
            let mut params = vec![("limit", "100".to_owned())];
            params.extend(before.take().map(|before| ("before", before)));
            let page: ThreadsData = retry(|| {
                let request = Request::new(route, LightMethod::Get)
                    .params(Some(params.clone()));
                self.http.fire(request)
            })
            .await?;

            before = page.threads.last().and_then(&cursor);
            let total = page.threads.len();
            // threads are archived after their last message
            threads.extend(page.threads.into_iter().filter(|thread| {
                thread
                    .thread_metadata
                    .and_then(|metadata| metadata.archive_timestamp)
                    .is_none_or(|time| intervals.start_by(*time))
            }));
            if !page.has_more || before.is_none() || total == 0 {
                return Ok(threads);
            }
        }
    }
}
impl History for DiscordHistory {
    async fn messages_after(
        &self,
        channel: ChannelId,
        after: MessageId,
    ) -> Result<Vec<Message>, ScanError> {
        retry(|| {
            let target = Some(MessagePagination::After(after));
            self.http.get_messages(channel, target, Some(PAGE_SIZE))
        })
        .await
    }

    async fn roles(&self, user: UserId) -> Result<Vec<RoleId>, ScanError> {
        if let Some(roles) = self.roles.lock().await.get(&user) {
            return Ok(roles.clone());
        }
        let member = self.member(user).await?;
        let roles = member.map(|member| member.roles).unwrap_or_default();
        self.roles.lock().await.insert(user, roles.clone());
        Ok(roles)
    }

    async fn reactors(
        &self,
        channel: ChannelId,
        message: MessageId,
        reaction: &MessageReaction,
    ) -> Result<Vec<User>, ScanError> {
        let emoji = reaction.reaction_type.as_data();
        let route = Route::ChannelMessageReactionEmoji {
            channel_id: channel,
            message_id: message,
            reaction: &emoji,
        };
        let details = &reaction.count_details;
        let mut users = Vec::new();
        // super reactions are listed separately, which serenity's own method
        // has no support for
        for (kind, count) in [("0", details.normal), ("1", details.burst)] {
            if count == 0 {
                continue;
            }
            let mut after = None;
            loop {
                let mut params =
                    vec![("type", kind.to_owned()), ("limit", "100".into())];
                params
                    .extend(after.map(|id: UserId| ("after", id.to_string())));
                let result: Result<Vec<User>, _> = retry(|| {
                    let request = Request::new(route, LightMethod::Get)
                        .params(Some(params.clone()));
                    self.http.fire(request)
                })
                .await;
                let page = match result {
                    Ok(page) => page,
                    // the message or reaction was just removed
                    Err(ScanError::NoAccess) => break,
                    // like for some deleted emojis; failing here would stop
                    // the rest of the channel from ever being scanned
                    Err(ScanError::Discord(e)) if is_bad_request(&e) => {
                        warn!("Can't tell who reacted to {message}: {e}");
                        break;
                    }
                    Err(e) => return Err(e),
                };
                let is_last = page.len() < 100;
                after = page.last().map(|user| user.id);
                users.extend(page);
                if is_last {
                    break;
                }
            }
        }
        Ok(users)
    }
}

/// Check if Discord rejected a request as invalid.
fn is_bad_request(error: &serenity::Error) -> bool {
    matches!(
        error,
        serenity::Error::Http(e)
            if HttpError::status_code(e).is_some_and(|s| s.as_u16() == 400)
    )
}

/// Check if the bot can read a channel's history.
fn can_read(
    guild: &Guild,
    channel: &GuildChannel,
    bot: &Member,
    kind: ChannelKind,
) -> bool {
    let mut needed =
        Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY;
    if matches!(kind, ChannelKind::Voice | ChannelKind::Stage) {
        needed |= Permissions::CONNECT;
    }
    guild.user_permissions_in(channel, bot).contains(needed)
}

/// Make a request, trying again if it fails for a reason that may go away.
///
/// Rate limits are already waited for by serenity.
async fn retry<T, F>(request: impl Fn() -> F) -> Result<T, ScanError>
where
    F: Future<Output = serenity::Result<T>>,
{
    let mut attempt = 1;
    loop {
        let error = match request().await {
            Ok(value) => return Ok(value),
            Err(e) => e,
        };
        let status = match &error {
            serenity::Error::Http(e) => HttpError::status_code(e),
            _ => None,
        };
        match status.map(|status| status.as_u16()) {
            Some(403 | 404) => return Err(ScanError::NoAccess),
            Some(400..=499) => return Err(ScanError::Discord(error.into())),
            _ if attempt == ATTEMPTS => {
                return Err(ScanError::Discord(error.into()));
            }
            _ => {
                warn!("A request failed, trying again: {error}");
                sleep(RETRY_DELAY * attempt).await;
                attempt += 1;
            }
        }
    }
}
