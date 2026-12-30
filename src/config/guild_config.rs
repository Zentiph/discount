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
#[serde(default, deny_unknown_fields)]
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
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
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
impl Default for FilterConfig {
    /// Creates a default `FilterConfig`.
    ///
    /// Field defaults:
    /// * include_bots: false
    /// * include_webhooks: false
    /// * include_system_messages: false
    /// * include_threads: true
    /// * include_forum_posts: true
    /// * include_voice_channels: true
    /// * include_stage_channels: true
    /// * include_announcement_channels: true
    /// * include_nsfw_channels: true
    /// * ignore_attachment_only_messages: true
    /// * ignore_sticker_only_messages: true
    /// * ignore_prefixed_messages: true
    /// * minimum_message_length: 0
    ///
    /// # Returns
    ///
    /// - `Self` - The default for a `FilterConfig`.
    fn default() -> Self {
        Self {
            include_bots: false,
            include_webhooks: false,
            include_system_messages: false,
            include_threads: true,
            include_forum_posts: true,
            include_voice_channels: true,
            include_stage_channels: true,
            include_announcement_channels: true,
            include_nsfw_channels: true,
            ignore_attachment_only_messages: true,
            ignore_sticker_only_messages: true,
            ignore_prefixed_messages: true,
            minimum_message_length: 0,
        }
    }
}

// determines what data fields to save per guild. always saved: message ID, channel, author, timestamp
/// A configuration of what data fields to save per guild.
///
/// Message ID, channel, author, and timestamp are always saved.
///
/// # Fields
///
/// - `include_content` (`bool`) - Whether to include the message's content.
/// - `include_character_count` (`bool`) - Whether to include the character count of the message.
/// - `include_word_count` (`bool`) - Whether to include the word count of the message.
/// - `include_attachment_count` (`bool`) - Whether to include the number of attachments on the message.
/// - `include_attachment_metadata` (`bool`) - Whether to include the metadata of the message's attachments (type, size).
/// - `include_embed_count` (`bool`) - Whether to include the number of embeds on the message.
/// - `include_sticker_count` (`bool`) - Whether to include the number of stickers on the message.
/// - `include_mention_count` (`bool`) - Whether to include the number of mentions on the message.
/// - `include_reactions` (`bool`) - Whether to include the reactions on the message.
/// - `include_reply_to_id` (`bool`) - Whether to include the ID of the replied-to message.
/// - `include_thread_info` (`bool`) - Whether to include information about the thread the message was sent in.
/// - `include_forum_info` (`bool`) - Whether to include information about the forum the message was sent in.
/// - `include_edited` (`bool`) - Whether to include if the message was edited.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct FieldConfig {
    pub include_content: bool,
    pub include_character_count: bool,
    pub include_word_count: bool,
    pub include_attachment_count: bool,
    pub include_attachment_metadata: bool,
    pub include_embed_count: bool,
    pub include_sticker_count: bool,
    pub include_mention_count: bool,
    pub include_reactions: bool,
    pub include_reply_to_id: bool,
    pub include_thread_info: bool,
    pub include_forum_info: bool,
    pub include_edited: bool,
}
impl FieldConfig {
    /// Creates a minimal `FieldConfig`.
    ///
    /// Field presets:
    /// * include_content: false
    /// * include_character_count: false
    /// * include_word_count: true
    /// * include_attachment_count: true
    /// * include_attachment_metadata: false
    /// * include_embed_count: true
    /// * include_sticker_count: true
    /// * include_mention_count: false
    /// * include_reactions: true
    /// * include_reply_to_id: false
    /// * include_thread_info: false
    /// * include_forum_info: false
    /// * include_edited: false
    ///
    /// # Returns
    ///
    /// - `Self` - The minimal default for a `FieldConfig`.
    pub fn minimal() -> Self {
        Self {
            include_content: false,
            include_character_count: false,
            include_word_count: true,
            include_attachment_count: true,
            include_attachment_metadata: false,
            include_embed_count: true,
            include_sticker_count: true,
            include_mention_count: false,
            include_reactions: true,
            include_reply_to_id: false,
            include_thread_info: false,
            include_forum_info: false,
            include_edited: false,
        }
    }

    /// Creates a standard `FieldConfig`.
    ///
    /// Field presets:
    /// * include_content: false
    /// * include_character_count: true
    /// * include_word_count: true
    /// * include_attachment_count: true
    /// * include_attachment_metadata: true
    /// * include_embed_count: true
    /// * include_sticker_count: true
    /// * include_mention_count: true
    /// * include_reactions: true
    /// * include_reply_to_id: true
    /// * include_thread_info: false
    /// * include_forum_info: false
    /// * include_edited: true
    ///
    /// # Returns
    ///
    /// - `Self` - The standard default for a `FieldConfig`.
    pub fn standard() -> Self {
        Self {
            include_content: false,
            include_character_count: true,
            include_word_count: true,
            include_attachment_count: true,
            include_attachment_metadata: true,
            include_embed_count: true,
            include_sticker_count: true,
            include_mention_count: true,
            include_reactions: true,
            include_reply_to_id: true,
            include_thread_info: false,
            include_forum_info: false,
            include_edited: true,
        }
    }

    /// Creates a `FieldConfig` with everything enabled.
    ///
    /// # Returns
    ///
    /// - `Self` - A `FieldConfig` with all fields enabled.
    pub fn everything() -> Self {
        Self {
            include_content: true,
            include_character_count: true,
            include_word_count: true,
            include_attachment_count: true,
            include_attachment_metadata: true,
            include_embed_count: true,
            include_sticker_count: true,
            include_mention_count: true,
            include_reactions: true,
            include_reply_to_id: true,
            include_thread_info: true,
            include_forum_info: true,
            include_edited: true,
        }
    }
}
impl Default for FieldConfig {
    /// Creates a default `FieldConfig`.
    ///
    /// This is the same as `FieldConfig::standard()`.
    ///
    /// # Returns
    ///
    /// - `Self` - The default for a `FieldConfig`.
    fn default() -> Self {
        Self::standard()
    }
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
    pub fields: FieldConfig,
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
            fields: Default::default(),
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
            .map(|item| {
                let raw = match item {
                    StringOrU64::U64(n) => n,
                    StringOrU64::Str(s) => {
                        s.parse().map_err(serde::de::Error::custom)?
                    }
                };
                if raw == 0 {
                    return Err(serde::de::Error::custom(
                        "Discord ID cannot be 0",
                    ));
                }
                Ok(T::from(raw))
            })
            .collect()
    }
}
