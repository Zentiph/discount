//! Per-guild configuration.

use std::collections::HashSet;

use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serenity::all::{ChannelId, RoleId, UserId};

use crate::config::time_range::TimeRange;

/// A filter mode for guild data.
///
/// # Variants
///
/// - `Blacklist` - Records everything EXCEPT what is blacklisted.
/// - `Whitelist` - Records ONLY what is whitelisted and ignores everything else.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum FilterMode {
    Blacklist,
    Whitelist,
}

/// A ruleset for a guild.
///
/// Contains IDs of various items of interest. These items will either be
/// ignored or sought out, based on a `GuildConfig`'s `FilterMode`.
///
/// # Fields
///
/// - `users` (`HashSet<UserId>`) - A set of user IDs to track.
/// - `roles` (`HashSet<RoleId>`) - A set of role IDs to track.
/// - `channels` (`HashSet<ChannelId>`) - A set of channel IDs to track.
/// - `categories` (`HashSet<ChannelId>`) - A set of category IDs to track.
/// - `threads` (`HashSet<ChannelId>`) - A set of thread IDs to track.
#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct RuleSet {
    #[serde(with = "id_set")]
    pub users: HashSet<UserId>,

    #[serde(with = "id_set")]
    pub roles: HashSet<RoleId>,

    #[serde(with = "id_set")]
    pub channels: HashSet<ChannelId>,

    #[serde(with = "id_set")]
    pub categories: HashSet<ChannelId>,

    #[serde(with = "id_set")]
    pub threads: HashSet<ChannelId>,
}

/// A configuration of how to filter logged messages.
///
/// # Fields
///
/// - `include_bots` (`bool`) - Whether to include messages from bots.
/// - `include_webhooks` (`bool`) - Whether to include webhooks.
/// - `include_system_messages` (`bool`) - Whether to include system messages (joins, boosts, pins).
/// - `include_threads` (`bool`) - Whether to include threads.
/// - `include_forum_posts` (`bool`) - Whether to include forum posts.
/// - `include_voice_channels` (`bool`) - Whether to include voice channel text chats.
/// - `include_stage_channels` (`bool`) - Whether to include stage channel text chats.
/// - `include_announcement_channels` (`bool`) - Whether to include announcement channels.
/// - `include_nsfw_channels` (`bool`) - Whether to include NSFW channels.
/// - `ignore_attachment_only_messages` (`bool`) - Whether to include attachment only messages (bare videos, images, audio).
/// - `ignore_sticker_only_messages` (`bool`) - Whether to include sticker only messages.
/// - `ignore_prefixed_messages` (`bool`) - Whether to include prefixed messages (useful for ignoring bot commands, like "!command").
/// - `minimum_message_length` (`u64`) - The minimum message length necessary to log a message.
#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct FilterConfig {
    pub include_bots: bool,
    pub include_webhooks: bool,
    pub include_system_messages: bool,
    pub include_threads: bool,
    pub include_forum_posts: bool,
    pub include_voice_channels: bool,
    pub include_stage_channels: bool,
    pub include_announcement_channels: bool,
    pub include_nsfw_channels: bool,

    pub ignore_attachment_only_messages: bool,
    pub ignore_sticker_only_messages: bool,
    pub ignore_prefixed_messages: bool,

    pub minimum_message_length: u64,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct GuildConfig {
    pub enabled: bool,

    pub timezone: Tz,
    pub time_ranges: Vec<TimeRange>,

    pub filter_mode: FilterMode,
    // save separate rulesets for blacklist and whitelist so swapping doesn't
    // lose config options
    pub blacklist: RuleSet,
    pub whitelist: RuleSet,

    pub filters: FilterConfig,
}
impl Default for GuildConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            timezone: Tz::UTC,
            time_ranges: Default::default(),
            filter_mode: FilterMode::Blacklist,
            blacklist: Default::default(),
            whitelist: Default::default(),
            filters: Default::default(),
        }
    }
}

/// A serde module for serializing/deserializing Discord IDs between sets of
/// numbers and their respective Id types.
mod id_set {
    use std::{collections::HashSet, hash::Hash};

    use serde::{Deserialize, Deserializer, Serializer, ser::SerializeSeq};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrU64 {
        U64(u64),
        Str(String),
    }

    pub fn serialize<T, S>(
        ids: &HashSet<T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        T: Copy + Into<u64>,
        S: Serializer,
    {
        let mut seq = serializer.serialize_seq(Some(ids.len()))?;
        for &id in ids {
            let raw = id.into();
            seq.serialize_element(&raw)?;
        }
        seq.end()
    }

    pub fn deserialize<'de, T, D>(
        deserializer: D,
    ) -> Result<HashSet<T>, D::Error>
    where
        T: Eq + Hash + From<u64>,
        D: Deserializer<'de>,
    {
        let items = Vec::<StringOrU64>::deserialize(deserializer)?;
        items
            .into_iter()
            .map(|item| match item {
                StringOrU64::U64(n) => Ok(T::from(n)),
                StringOrU64::Str(s) => s
                    .parse::<u64>()
                    .map(T::from)
                    .map_err(serde::de::Error::custom),
            })
            .collect()
    }
}
