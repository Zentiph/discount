//! Decides which messages get logged.
//!
//! Nothing in here depends on a Discord connection, so that every rule can be
//! tested with plain data.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serenity::all::{ChannelId, RoleId, Timestamp, UserId};

use crate::config::guild_config::{
    FilterConfig, FilterMode, GuildConfig, RuleSet,
};

/// What kind of author sent a message.
///
/// # Variants
///
/// - `User` - A regular user.
/// - `Bot` - A bot user.
/// - `Webhook` - A webhook. Use this over `Bot` if a message has a webhook ID, even if Discord marks its author as a bot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthorKind {
    User,
    Bot,
    Webhook,
}

/// What kind of channel a message is in. For threads, this is the parent's kind.
///
/// # Variants
///
/// - `Text` - A regular text channel.
/// - `Announcement` - An announcement channel.
/// - `Forum` - A forum channel, where every thread is a forum post.
/// - `Voice` - A voice channel's text chat.
/// - `Stage` - A stage channel's text chat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChannelKind {
    Text,
    Announcement,
    Forum,
    Voice,
    Stage,
}

/// Where a message was sent.
///
/// # Fields
///
/// - `channel` (`ChannelId`) - The channel, or the parent channel if sent in a thread.
/// - `kind` (`ChannelKind`) - The kind of `channel`.
/// - `nsfw` (`bool`) - Whether `channel` is marked as NSFW.
/// - `category` (`Option<ChannelId>`) - The category `channel` is in, if any.
/// - `thread` (`Option<ChannelId>`) - The thread or forum post, if sent in one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Location {
    pub channel: ChannelId,
    pub kind: ChannelKind,
    pub nsfw: bool,
    pub category: Option<ChannelId>,
    pub thread: Option<ChannelId>,
}

/// The parts of a message needed to decide whether to log it.
///
/// # Fields
///
/// - `author` (`UserId`) - The author's ID.
/// - `author_kind` (`AuthorKind`) - The kind of author.
/// - `author_roles` (`Vec<RoleId>`) - The author's roles.
/// - `location` (`Location`) - Where the message was sent.
/// - `timestamp` (`Timestamp`) - When the message was sent.
/// - `is_system` (`bool`) - Whether this is a system message (joins, boosts, pins).
/// - `content` (`String`) - The message's text.
/// - `has_attachments` (`bool`) - Whether the message has any attachments.
/// - `has_stickers` (`bool`) - Whether the message has any stickers.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MessageInfo {
    pub author: UserId,
    pub author_kind: AuthorKind,
    pub author_roles: Vec<RoleId>,
    pub location: Location,
    pub timestamp: Timestamp,
    pub is_system: bool,
    pub content: String,
    pub has_attachments: bool,
    pub has_stickers: bool,
}

/// Decide whether a message should be logged.
///
/// A message must be inside a time range, pass every filter, and be allowed by
/// the active list.
///
/// # Arguments
///
/// - `message` (`&MessageInfo`) - The message to check.
/// - `config` (`&GuildConfig`) - The config of the guild it was sent in.
/// - `now` (`DateTime<Utc>`) - The time to resolve relative time ranges with.
///
/// # Returns
///
/// - `Result<bool, String>` - Whether to log the message.
///
/// # Errors
///
/// * If a time range cannot be resolved.
pub fn should_log(
    message: &MessageInfo,
    config: &GuildConfig,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    Ok(config.enabled
        && passes_author_filters(message, &config.filters)
        && passes_location_filters(&message.location, &config.filters)
        && passes_content_filters(message, &config.filters)
        && passes_lists(message, config)
        && config.in_time_ranges(message.timestamp, now)?)
}

/// Check if any message in a location could be logged.
///
/// # Arguments
///
/// - `location` (`&Location`) - The location.
/// - `config` (`&GuildConfig`) - The config of the guild it's in.
///
/// # Returns
///
/// - `bool` - Whether messages there can pass.
pub fn allows_location(location: &Location, config: &GuildConfig) -> bool {
    passes_location_filters(location, &config.filters)
        && passes_location_list(location, config)
}

/// Check if any thread in a channel could have messages that are logged.
///
/// # Arguments
///
/// - `channel` (`&Location`) - The location of the channel.
/// - `config` (`&GuildConfig`) - The config of the guild it's in.
///
/// # Returns
///
/// - `bool` - Whether it's worth looking for threads there.
pub fn allows_threads_in(channel: &Location, config: &GuildConfig) -> bool {
    let has_threads =
        !matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage);
    let any_thread = Location {
        thread: Some(channel.channel), // only matters that there is one
        ..channel.clone()
    };
    // a thread can be whitelisted without its channel
    let may_be_listed = passes_location_list(channel, config)
        || (config.filter_mode == FilterMode::Whitelist
            && !config.whitelist.threads.is_empty());

    has_threads
        && passes_location_filters(&any_thread, &config.filters)
        && may_be_listed
}

/// Check the filters for who or what sent a message.
fn passes_author_filters(
    message: &MessageInfo,
    filters: &FilterConfig,
) -> bool {
    let kind_allowed = match message.author_kind {
        AuthorKind::User => true,
        AuthorKind::Bot => filters.include_bots,
        AuthorKind::Webhook => filters.include_webhooks,
    };
    kind_allowed && (!message.is_system || filters.include_system_messages)
}

/// Check the filters for where a message was sent.
fn passes_location_filters(
    location: &Location,
    filters: &FilterConfig,
) -> bool {
    let kind_allowed = match location.kind {
        ChannelKind::Text => true,
        ChannelKind::Announcement => filters.include_announcement_channels,
        ChannelKind::Forum => filters.include_forum_posts,
        ChannelKind::Voice => filters.include_voice_channels,
        ChannelKind::Stage => filters.include_stage_channels,
    };
    // forum posts are threads too, but have their own filter
    let is_regular_thread =
        location.thread.is_some() && location.kind != ChannelKind::Forum;

    kind_allowed
        && (!is_regular_thread || filters.include_threads)
        && (!location.nsfw || filters.include_nsfw_channels)
}

/// Check the filters for what a message contains.
///
/// System messages always pass, since their content isn't written by a user.
fn passes_content_filters(
    message: &MessageInfo,
    filters: &FilterConfig,
) -> bool {
    if message.is_system {
        return true;
    }

    let text = message.content.trim();
    if text.is_empty() {
        // with both attachments and stickers, either being wanted is enough
        let has_any = message.has_attachments || message.has_stickers;
        let wanted = (message.has_attachments
            && !filters.ignore_attachment_only_messages)
            || (message.has_stickers && !filters.ignore_sticker_only_messages);
        return !has_any || wanted;
    }

    let is_prefixed = filters.ignore_prefixed_messages
        && filters
            .prefixes
            .iter()
            .any(|prefix| !prefix.is_empty() && text.starts_with(prefix));

    !is_prefixed
        && text.chars().count() as u64 >= filters.minimum_message_length
}

/// Check a message against the active list.
///
/// - Blacklist: any match on the author or location blocks the message.
/// - Whitelist: the author and location must both match. If the whitelist only
///   has one of the two kinds of entries, only that kind is checked. An empty
///   whitelist allows nothing.
fn passes_lists(message: &MessageInfo, config: &GuildConfig) -> bool {
    let rules = config.active_list();
    let author_allowed = match config.filter_mode {
        FilterMode::Blacklist => !matches_author(message, rules),
        FilterMode::Whitelist => {
            (rules.users.is_empty() && rules.roles.is_empty())
                || matches_author(message, rules)
        }
    };
    author_allowed && passes_location_list(&message.location, config)
}

/// Check a location against the active list. See `passes_lists`.
fn passes_location_list(location: &Location, config: &GuildConfig) -> bool {
    let rules = config.active_list();
    match config.filter_mode {
        FilterMode::Blacklist => !matches_location(location, rules),
        FilterMode::Whitelist => {
            let any_author = rules.users.is_empty() && rules.roles.is_empty();
            let any_location = rules.channels.is_empty()
                && rules.categories.is_empty()
                && rules.threads.is_empty();
            matches_location(location, rules) || (any_location && !any_author)
        }
    }
}

/// Check if a ruleset has a message's author or any of their roles.
fn matches_author(message: &MessageInfo, rules: &RuleSet) -> bool {
    rules.users.contains(&message.author)
        || message
            .author_roles
            .iter()
            .any(|role| rules.roles.contains(role))
}

/// Check if a ruleset has a location's thread, channel, or category.
fn matches_location(location: &Location, rules: &RuleSet) -> bool {
    let has = |set: &HashSet<ChannelId>, id: Option<ChannelId>| {
        id.is_some_and(|id| set.contains(&id))
    };
    rules.channels.contains(&location.channel)
        || has(&rules.categories, location.category)
        || has(&rules.threads, location.thread)
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: u64 = 1;
    const ROLE: u64 = 2;
    const CHANNEL: u64 = 3;
    const CATEGORY: u64 = 4;
    const THREAD: u64 = 5;
    const OTHER: u64 = 99;

    fn now() -> DateTime<Utc> {
        "2026-06-15T12:00:00Z".parse().unwrap()
    }

    /// A message in a thread that passes the default config.
    fn message() -> MessageInfo {
        MessageInfo {
            author: UserId::new(USER),
            author_kind: AuthorKind::User,
            author_roles: vec![RoleId::new(OTHER), RoleId::new(ROLE)],
            location: Location {
                channel: ChannelId::new(CHANNEL),
                kind: ChannelKind::Text,
                nsfw: false,
                category: Some(ChannelId::new(CATEGORY)),
                thread: Some(ChannelId::new(THREAD)),
            },
            timestamp: now().into(),
            is_system: false,
            content: "hello".into(),
            has_attachments: false,
            has_stickers: false,
        }
    }

    fn logs(message: &MessageInfo, config: &GuildConfig) -> bool {
        should_log(message, config, now()).unwrap()
    }

    fn with_filters(edit: impl FnOnce(&mut FilterConfig)) -> GuildConfig {
        let mut config = GuildConfig::default();
        edit(&mut config.filters);
        config
    }

    /// A config with the same rules on the active list only.
    fn with_list(mode: FilterMode, rules: &str) -> GuildConfig {
        let rules = toml::from_str(rules).unwrap();
        let mut config = GuildConfig::default();
        match mode {
            FilterMode::Blacklist => config.blacklist = rules,
            FilterMode::Whitelist => config.whitelist = rules,
        }
        config.filter_mode = mode;
        config
    }

    #[test]
    fn default_config_logs_regular_messages() {
        assert!(logs(&message(), &GuildConfig::default()));
    }

    #[test]
    fn disabled_config_logs_nothing() {
        let config = GuildConfig {
            enabled: false,
            ..Default::default()
        };
        assert!(!logs(&message(), &config));
    }

    #[test]
    fn time_ranges_are_applied() {
        let config: GuildConfig = toml::from_str(
            r#"
            [[time_ranges]]
            name = "week"
            start = "-7d"
            "#,
        )
        .unwrap();
        let mut msg = message();
        assert!(logs(&msg, &config));

        msg.timestamp = "2026-06-01T00:00:00Z".parse().unwrap();
        assert!(!logs(&msg, &config));
    }

    #[test]
    fn author_filters() {
        type Case = (fn(&mut MessageInfo), fn(&mut FilterConfig, bool));
        let cases: [Case; 3] = [
            (
                |m| m.author_kind = AuthorKind::Bot,
                |f, on| f.include_bots = on,
            ),
            (
                |m| m.author_kind = AuthorKind::Webhook,
                |f, on| f.include_webhooks = on,
            ),
            (
                |m| m.is_system = true,
                |f, on| f.include_system_messages = on,
            ),
        ];
        for (i, (edit, set)) in cases.into_iter().enumerate() {
            let mut msg = message();
            edit(&mut msg);
            for on in [true, false] {
                let config = with_filters(|f| set(f, on));
                assert_eq!(logs(&msg, &config), on, "case {i}");
                assert!(logs(&message(), &config), "case {i}");
            }
        }
    }

    #[test]
    fn location_filters() {
        type Case = (fn(&mut Location), fn(&mut FilterConfig, bool));
        let cases: [Case; 6] = [
            (|_| {}, |f, on| f.include_threads = on),
            (
                |l| l.kind = ChannelKind::Forum,
                |f, on| f.include_forum_posts = on,
            ),
            (
                |l| l.kind = ChannelKind::Voice,
                |f, on| f.include_voice_channels = on,
            ),
            (
                |l| l.kind = ChannelKind::Stage,
                |f, on| f.include_stage_channels = on,
            ),
            (
                |l| l.kind = ChannelKind::Announcement,
                |f, on| f.include_announcement_channels = on,
            ),
            (|l| l.nsfw = true, |f, on| f.include_nsfw_channels = on),
        ];
        let mut plain = message();
        plain.location.thread = None;

        for (i, (edit, set)) in cases.into_iter().enumerate() {
            let mut msg = message();
            edit(&mut msg.location);
            for on in [true, false] {
                let config = with_filters(|f| set(f, on));
                assert_eq!(logs(&msg, &config), on, "case {i}");
                assert!(logs(&plain, &config), "case {i}");
            }
        }
    }

    #[test]
    fn forum_posts_ignore_thread_filter() {
        let mut msg = message();
        msg.location.kind = ChannelKind::Forum;
        assert!(logs(&msg, &with_filters(|f| f.include_threads = false)));
    }

    #[test]
    fn messages_without_text() {
        // (attachments, stickers, ignore attachments, ignore stickers, logged)
        for (attachments, stickers, ignore_a, ignore_s, expected) in [
            (true, false, true, false, false),
            (true, false, false, true, true),
            (false, true, false, true, false),
            (false, true, true, false, true),
            (true, true, true, true, false),
            (true, true, true, false, true),
            (true, true, false, true, true),
            (false, false, true, true, true),
        ] {
            let config = with_filters(|f| {
                f.ignore_attachment_only_messages = ignore_a;
                f.ignore_sticker_only_messages = ignore_s;
                // only applies to messages with text
                f.minimum_message_length = 5;
            });
            let mut msg = message();
            msg.has_attachments = attachments;
            msg.has_stickers = stickers;
            assert!(logs(&msg, &config));

            msg.content = " \n".into();
            assert_eq!(
                logs(&msg, &config),
                expected,
                "{attachments} {stickers} {ignore_a} {ignore_s}"
            );
        }
    }

    #[test]
    fn minimum_length_counts_characters() {
        let config = with_filters(|f| f.minimum_message_length = 3);
        for (content, expected) in [
            ("hey", true),
            ("hi", false),
            ("  hi  ", false),
            ("éé", false),
        ] {
            let mut msg = message();
            msg.content = content.into();
            assert_eq!(logs(&msg, &config), expected, "{content}");
        }
    }

    #[test]
    fn prefixed_messages() {
        let logs_with = |content: &str, ignore: bool, prefixes: &[&str]| {
            let mut msg = message();
            msg.content = content.into();
            let config = with_filters(|f| {
                f.ignore_prefixed_messages = ignore;
                f.prefixes = prefixes.iter().map(|&p| p.into()).collect();
            });
            logs(&msg, &config)
        };
        assert!(!logs_with("!play", true, &["!"]));
        assert!(!logs_with("  !play", true, &["!"]));
        assert!(!logs_with("pls beg", true, &["!", "pls "]));
        assert!(logs_with("hey!", true, &["!"]));
        assert!(logs_with("?play", true, &["!"]));
        assert!(logs_with("!play", false, &["!"]));
        // an empty prefix would otherwise match everything
        assert!(logs_with("hello", true, &[""]));
    }

    #[test]
    fn system_messages_skip_content_filters() {
        let config = with_filters(|f| {
            f.include_system_messages = true;
            f.minimum_message_length = 50;
        });
        let mut msg = message();
        msg.is_system = true;
        assert!(logs(&msg, &config));
    }

    #[test]
    fn each_list_target_matches() {
        for (key, id) in [
            ("users", USER),
            ("roles", ROLE),
            ("channels", CHANNEL),
            ("categories", CATEGORY),
            ("threads", THREAD),
        ] {
            for (id, matches) in [(id, true), (1000, false)] {
                let rules = format!("{key} = [{id}]");
                let blacklist = with_list(FilterMode::Blacklist, &rules);
                assert_eq!(logs(&message(), &blacklist), !matches, "{rules}");

                let whitelist = with_list(FilterMode::Whitelist, &rules);
                assert_eq!(logs(&message(), &whitelist), matches, "{rules}");
            }
        }
    }

    #[test]
    fn whitelist_needs_author_and_location() {
        for (user, channel, expected) in [
            (USER, CHANNEL, true),
            (USER, OTHER, false),
            (OTHER, CHANNEL, false),
            (OTHER, OTHER, false),
        ] {
            let config = with_list(
                FilterMode::Whitelist,
                &format!("users = [{user}]\nchannels = [{channel}]"),
            );
            assert_eq!(logs(&message(), &config), expected);
        }
    }

    #[test]
    fn blacklist_needs_only_one_match() {
        for rules in [
            "users = [1]\nchannels = [99]",
            "users = [99]\nchannels = [3]",
        ] {
            let config = with_list(FilterMode::Blacklist, rules);
            assert!(!logs(&message(), &config), "{rules}");
        }
    }

    #[test]
    fn empty_lists() {
        assert!(logs(&message(), &with_list(FilterMode::Blacklist, "")));
        assert!(!logs(&message(), &with_list(FilterMode::Whitelist, "")));
    }

    #[test]
    fn channels_worth_scanning() {
        let thread = message().location;
        let channel = Location {
            thread: None,
            ..thread.clone()
        };
        // (mode, rules, channel allowed, threads in it, this thread)
        for (mode, rules, own, threads, this) in [
            (FilterMode::Blacklist, "", true, true, true),
            (FilterMode::Blacklist, "users = [1]", true, true, true),
            (FilterMode::Blacklist, "channels = [3]", false, false, false),
            (
                FilterMode::Blacklist,
                "categories = [4]",
                false,
                false,
                false,
            ),
            (FilterMode::Blacklist, "threads = [5]", true, true, false),
            (FilterMode::Whitelist, "", false, false, false),
            (FilterMode::Whitelist, "users = [1]", true, true, true),
            (FilterMode::Whitelist, "channels = [3]", true, true, true),
            (
                FilterMode::Whitelist,
                "channels = [99]",
                false,
                false,
                false,
            ),
            (FilterMode::Whitelist, "threads = [5]", false, true, true),
        ] {
            let config = with_list(mode, rules);
            assert_eq!(allows_location(&channel, &config), own, "{rules}");
            assert_eq!(
                allows_threads_in(&channel, &config),
                threads,
                "{rules}"
            );
            assert_eq!(allows_location(&thread, &config), this, "{rules}");
        }

        let no_threads = with_filters(|f| f.include_threads = false);
        assert!(allows_location(&channel, &no_threads));
        assert!(!allows_threads_in(&channel, &no_threads));
        let forum = Location {
            kind: ChannelKind::Forum,
            ..channel.clone()
        };
        assert!(allows_threads_in(&forum, &no_threads));
        let voice = Location {
            kind: ChannelKind::Voice,
            ..channel
        };
        assert!(!allows_threads_in(&voice, &GuildConfig::default()));
    }

    #[test]
    fn inactive_list_is_not_applied() {
        let mut config = with_list(FilterMode::Blacklist, "users = [1]");
        config.filter_mode = FilterMode::Whitelist;
        config.whitelist.users.insert(UserId::new(USER));
        assert!(logs(&message(), &config));
    }
}
