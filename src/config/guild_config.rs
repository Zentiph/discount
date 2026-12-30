//! Per-guild configuration.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Deserializer, Serialize};
use serenity::all::{ChannelId, RoleId, Timestamp, UserId};
use toml::{Table, Value};
use tracing::warn;

use crate::config::time_range::TimeRange;

/// The current version of the `GuildConfig` format.
///
/// Increase this when a change needs saved configs to be migrated.
pub const GUILD_CONFIG_VERSION: u32 = 1;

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
/// - `ignore_attachment_only_messages` (`bool`) - Whether to ignore attachment only messages (bare videos, images, audio).
/// - `ignore_sticker_only_messages` (`bool`) - Whether to ignore sticker only messages.
/// - `ignore_prefixed_messages` (`bool`) - Whether to ignore messages starting with any of `prefixes` (useful for ignoring bot commands, like "!command").
/// - `prefixes` (`Vec<String>`) - The prefixes to look for if `ignore_prefixed_messages` is on.
/// - `minimum_message_length` (`u64`) - The minimum length in characters for a message with text to be logged.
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
    pub prefixes: Vec<String>,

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
    /// * prefixes: "!"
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
            prefixes: vec!["!".into()],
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
/// - `include_stickers` (`bool`) - Whether to include which stickers are on the message.
/// - `include_mention_count` (`bool`) - Whether to include the number of mentions on the message.
/// - `include_mentioned_users` (`bool`) - Whether to include which users the message mentions.
/// - `include_reactions` (`bool`) - Whether to include the reactions on the message.
/// - `include_reactors` (`bool`) - Whether to include who reacted to the message. Needs `include_reactions`, and makes scans slower.
/// - `include_reply_to_id` (`bool`) - Whether to include the ID of the replied-to message.
/// - `include_thread_info` (`bool`) - Whether to include information about the thread the message was sent in.
/// - `include_forum_info` (`bool`) - Whether to include information about the forum the message was sent in.
/// - `include_edited` (`bool`) - Whether to include if the message was edited.
/// - `include_deleted` (`bool`) - Whether to include if the message was deleted.
/// - `include_emojis` (`bool`) - Whether to include the emojis used in the message's text.
/// - `include_link_presence` (`bool`) - Whether to include if the message contains a link.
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
    pub include_stickers: bool,
    pub include_mention_count: bool,
    pub include_mentioned_users: bool,
    pub include_reactions: bool,
    pub include_reactors: bool,
    pub include_reply_to_id: bool,
    pub include_thread_info: bool,
    pub include_forum_info: bool,
    pub include_edited: bool,
    pub include_deleted: bool,
    pub include_emojis: bool,
    pub include_link_presence: bool,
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
    /// * include_stickers: false
    /// * include_mention_count: false
    /// * include_mentioned_users: false
    /// * include_reactions: true
    /// * include_reactors: false
    /// * include_reply_to_id: false
    /// * include_thread_info: false
    /// * include_forum_info: false
    /// * include_edited: false
    /// * include_deleted: false
    /// * include_emojis: false
    /// * include_link_presence: false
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
            include_stickers: false,
            include_mention_count: false,
            include_mentioned_users: false,
            include_reactions: true,
            include_reactors: false,
            include_reply_to_id: false,
            include_thread_info: false,
            include_forum_info: false,
            include_edited: false,
            include_deleted: false,
            include_emojis: false,
            include_link_presence: false,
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
    /// * include_stickers: false
    /// * include_mention_count: true
    /// * include_mentioned_users: false
    /// * include_reactions: true
    /// * include_reactors: false
    /// * include_reply_to_id: true
    /// * include_thread_info: false
    /// * include_forum_info: false
    /// * include_edited: true
    /// * include_deleted: true
    /// * include_emojis: false
    /// * include_link_presence: false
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
            include_stickers: false,
            include_mention_count: true,
            include_mentioned_users: false,
            include_reactions: true,
            include_reactors: false,
            include_reply_to_id: true,
            include_thread_info: false,
            include_forum_info: false,
            include_edited: true,
            include_deleted: true,
            include_emojis: false,
            include_link_presence: false,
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
            include_stickers: true,
            include_mention_count: true,
            include_mentioned_users: true,
            include_reactions: true,
            include_reactors: true,
            include_reply_to_id: true,
            include_thread_info: true,
            include_forum_info: true,
            include_edited: true,
            include_deleted: true,
            include_emojis: true,
            include_link_presence: true,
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

/// A configuration of logging settings for a singular guild.
///
/// # Fields
///
/// - `version` (`u32`) - The version of the config format. Assumed to be the current one if missing.
/// - `enabled` (`bool`) - Whether this configuration is enabled.
/// - `timezone` (`Tz`) - The timezone for `time_ranges` dates and times that have no UTC offset (IANA name, like "America/New_York").
/// - `time_ranges` (`Vec<TimeRange>`) - The time ranges to log messages in.
/// - `update_on_rescan` (`bool`) - Whether scanning messages that are already stored updates them, instead of skipping them.
/// - `filter_mode` (`FilterMode`) - The filter mode.
/// - `blacklist` (`RuleSet`) - The rules to apply if filter_mode is `FilterMode::Blacklist`.
/// - `whitelist` (`RuleSet`) - The rules to apply if filter_mode is `FilterMode::Whitelist`.
/// - `filters` (`FilterConfig`) - The filters to apply to potentially-logged messages.
/// - `fields` (`FieldConfig`) - The fields to store on logged messages.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct GuildConfig {
    #[serde(deserialize_with = "deserialize_version")]
    pub version: u32,

    pub enabled: bool,

    pub timezone: Tz,
    pub time_ranges: Vec<TimeRange>,
    pub update_on_rescan: bool,

    pub filter_mode: FilterMode,
    // save separate rulesets for blacklist and whitelist so swapping doesn't
    // lose config options
    pub blacklist: RuleSet,
    pub whitelist: RuleSet,

    pub filters: FilterConfig,
    pub fields: FieldConfig,
}
impl GuildConfig {
    /// Checks if a Discord timestamp is within any of this guild's time ranges.
    ///
    /// Local times are interpreted in the guild's timezone. If the guild has no
    /// time ranges, every timestamp is accepted.
    ///
    /// # Arguments
    ///
    /// - `&self` (`GuildConfig`) - The config to check with.
    /// - `ts` (`Timestamp`) - The `Timestamp` to check.
    /// - `now` (`DateTime<Utc>`) - The time to resolve relative times with.
    ///
    /// # Returns
    ///
    /// - `Result<bool, String>` - The result of the check.
    ///
    /// # Errors
    ///
    /// * If a time range cannot be resolved.
    pub fn in_time_ranges(
        &self,
        ts: Timestamp,
        now: DateTime<Utc>,
    ) -> Result<bool, String> {
        if self.time_ranges.is_empty() {
            return Ok(true);
        }
        for range in &self.time_ranges {
            if range.contains(ts, now, self.timezone)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Get the list that's used in the current filter mode.
    ///
    /// # Returns
    ///
    /// - `&RuleSet` - The blacklist or whitelist.
    pub fn active_list(&self) -> &RuleSet {
        match self.filter_mode {
            FilterMode::Blacklist => &self.blacklist,
            FilterMode::Whitelist => &self.whitelist,
        }
    }

    /// Check if a user is on the blacklist while it's in use.
    ///
    /// Nothing is stored about them, even on the messages of others.
    ///
    /// # Arguments
    ///
    /// - `user` (`UserId`) - The user.
    ///
    /// # Returns
    ///
    /// - `bool` - Whether they're blocked. Blocked roles aren't checked.
    pub fn blocks_user(&self, user: UserId) -> bool {
        self.filter_mode == FilterMode::Blacklist
            && self.blacklist.users.contains(&user)
    }

    /// Get the settings that decide which messages are logged, as text.
    ///
    /// If this changes, messages that were skipped before may be wanted now.
    ///
    /// # Returns
    ///
    /// - `Result<String, String>` - The settings. Equal ones always give the same text.
    ///
    /// # Errors
    ///
    /// * If an ID is too high to be written as TOML.
    pub fn scan_fingerprint(&self) -> Result<String, String> {
        fn sort_ids(value: &mut Value) {
            match value {
                Value::Array(items) => {
                    // sets of IDs are in random order
                    if items.iter().all(Value::is_integer) {
                        items.sort_by_key(Value::as_integer);
                    }
                    items.iter_mut().for_each(sort_ids);
                }
                Value::Table(table) => {
                    table.iter_mut().for_each(|(_, value)| sort_ids(value));
                }
                _ => {}
            }
        }

        let mut settings = Table::new();
        for (key, value) in [
            ("timezone", Value::try_from(self.timezone)),
            ("time_ranges", Value::try_from(&self.time_ranges)),
            ("filter_mode", Value::try_from(&self.filter_mode)),
            ("list", Value::try_from(self.active_list())),
            ("filters", Value::try_from(&self.filters)),
        ] {
            let mut value = value.map_err(|e| e.to_string())?;
            sort_ids(&mut value);
            settings.insert(key.to_owned(), value);
        }
        Ok(settings.to_string())
    }

    /// Logs a warning for each time range that can't currently match anything.
    ///
    /// # Arguments
    ///
    /// - `&self` (`GuildConfig`) - The config to check.
    /// - `section` (`&str`) - The section of the config file to mention.
    /// - `now` (`DateTime<Utc>`) - The time to resolve relative times with.
    pub fn warn_unusable_time_ranges(&self, section: &str, now: DateTime<Utc>) {
        for range in &self.time_ranges {
            let name = range.name();
            match range.is_empty(now, self.timezone) {
                Ok(false) => {}
                Ok(true) => warn!(
                    "Time range '{name}' in [{section}] matches nothing: its end is before its start (it may have expired)"
                ),
                Err(e) => {
                    warn!(
                        "Time range '{name}' in [{section}] cannot be resolved: {e}"
                    );
                }
            }
        }
    }
}
impl Default for GuildConfig {
    /// Creates a default `GuildConfig`.
    ///
    /// Default fields:
    /// * version: GUILD_CONFIG_VERSION
    /// * enabled: true
    /// * timezone: UTC
    /// * time_ranges: empty Vec
    /// * update_on_rescan: false
    /// * filter_mode: Blacklist
    /// * blacklist: empty ruleset
    /// * whitelist: empty ruleset
    /// * filters: default FilterConfig
    /// * fields: default FieldConfig
    ///
    /// # Returns
    ///
    /// - `Self` - The default for a `GuildConfig`.
    fn default() -> Self {
        Self {
            version: GUILD_CONFIG_VERSION,
            enabled: true,
            timezone: Tz::UTC,
            time_ranges: Default::default(),
            update_on_rescan: false,
            filter_mode: FilterMode::Blacklist,
            blacklist: Default::default(),
            whitelist: Default::default(),
            filters: Default::default(),
            fields: Default::default(),
        }
    }
}

/// Deserialize a `GuildConfig` version, rejecting unsupported ones.
///
/// # Errors
///
/// * If the version is 0 or newer than `GUILD_CONFIG_VERSION`.
fn deserialize_version<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let version = u32::deserialize(deserializer)?;
    if !(1..=GUILD_CONFIG_VERSION).contains(&version) {
        return Err(serde::de::Error::custom(format!(
            "Unsupported guild config version {version} (newest supported: {GUILD_CONFIG_VERSION})"
        )));
    }
    Ok(version)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_versions_are_rejected() {
        let parse = |version: u32| {
            toml::from_str::<GuildConfig>(&format!("version = {version}"))
        };
        assert!(parse(GUILD_CONFIG_VERSION).is_ok());
        assert!(parse(0).is_err());
        assert!(parse(GUILD_CONFIG_VERSION + 1).is_err());
    }

    #[test]
    fn invalid_ids_are_rejected() {
        for id in ["0", r#""0""#, "-1", r#""abc""#] {
            for key in ["users", "roles", "channels", "categories", "threads"] {
                let raw = format!("[blacklist]\n{key} = [{id}]");
                assert!(
                    toml::from_str::<GuildConfig>(&raw).is_err(),
                    "accepted {key} = [{id}]"
                );
            }
        }
    }

    #[test]
    fn ids_can_be_integers_or_strings() {
        const A: u64 = 175928847299117063;
        const B: u64 = 1234567890123456789;
        let expected = HashSet::from([UserId::new(A), UserId::new(B)]);

        for ids in [
            format!("[{A}, {B}]"),
            format!(r#"["{A}", "{B}"]"#),
            format!(r#"[{A}, "{B}"]"#),
        ] {
            let config: GuildConfig =
                toml::from_str(&format!("[blacklist]\nusers = {ids}")).unwrap();
            assert_eq!(config.blacklist.users, expected);
        }
    }

    #[test]
    fn unknown_nested_keys_are_rejected() {
        for (section, valid) in [
            ("[blacklist]", "users = [1]"),
            ("[whitelist]", "users = [1]"),
            ("[filters]", "include_bots = true"),
            ("[fields]", "include_content = true"),
            ("[[time_ranges]]", r#"name = "a""#),
        ] {
            let valid = format!("{section}\n{valid}");
            assert!(toml::from_str::<GuildConfig>(&valid).is_ok(), "{section}");

            let invalid = format!("{valid}\nunknown_key = 1");
            assert!(
                toml::from_str::<GuildConfig>(&invalid).is_err(),
                "accepted unknown key in {section}"
            );
        }
    }

    #[test]
    fn partial_config_keeps_other_defaults() {
        let config: GuildConfig =
            toml::from_str("[filters]\ninclude_bots = true").unwrap();
        let expected = GuildConfig {
            filters: FilterConfig {
                include_bots: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(config, expected);
    }

    #[test]
    fn full_config_survives_toml_round_trip() {
        let rules = |base: u64| RuleSet {
            users: HashSet::from([UserId::new(base), UserId::new(base + 1)]),
            roles: HashSet::from([RoleId::new(base + 2)]),
            channels: HashSet::from([ChannelId::new(base + 3)]),
            categories: HashSet::from([ChannelId::new(base + 4)]),
            threads: HashSet::from([ChannelId::new(base + 5)]),
        };
        // every value except version differs from its default
        let config = GuildConfig {
            version: GUILD_CONFIG_VERSION,
            enabled: false,
            timezone: Tz::America__New_York,
            time_ranges: vec![
                TimeRange::parse("week", Some("-7d"), None).unwrap(),
                TimeRange::parse(
                    "fixed",
                    Some("2026-01-01"),
                    Some("2026-02-01T00:00:00Z"),
                )
                .unwrap(),
            ],
            update_on_rescan: true,
            filter_mode: FilterMode::Whitelist,
            blacklist: rules(175928847299117063),
            whitelist: rules(1234567890123456789),
            filters: FilterConfig {
                include_bots: true,
                include_webhooks: true,
                include_system_messages: true,
                include_threads: false,
                include_forum_posts: false,
                include_voice_channels: false,
                include_stage_channels: false,
                include_announcement_channels: false,
                include_nsfw_channels: false,
                ignore_attachment_only_messages: false,
                ignore_sticker_only_messages: false,
                ignore_prefixed_messages: false,
                prefixes: vec!["?".into(), "pls ".into()],
                minimum_message_length: 5,
            },
            fields: FieldConfig {
                include_content: true,
                include_character_count: false,
                include_word_count: false,
                include_attachment_count: false,
                include_attachment_metadata: false,
                include_embed_count: false,
                include_sticker_count: false,
                include_stickers: false,
                include_mention_count: false,
                include_mentioned_users: false,
                include_reactions: false,
                include_reactors: false,
                include_reply_to_id: false,
                include_thread_info: true,
                include_forum_info: true,
                include_edited: false,
                include_deleted: false,
                include_emojis: false,
                include_link_presence: false,
            },
        };
        let saved = toml::to_string(&config).unwrap();
        assert_eq!(toml::from_str::<GuildConfig>(&saved).unwrap(), config);
    }

    #[test]
    fn time_ranges_use_guild_timezone() {
        let config = |tz: &str| {
            toml::from_str::<GuildConfig>(&format!(
                r#"
                timezone = "{tz}"
                [[time_ranges]]
                name = "new year"
                start = "2026-01-01"
                end = "2026-01-01"
                "#
            ))
            .unwrap()
        };
        let now: DateTime<Utc> = "2026-01-01T02:00:00Z".parse().unwrap();

        assert!(config("UTC").in_time_ranges(now.into(), now).unwrap());
        // still December 31st in New York
        assert!(
            !config("America/New_York")
                .in_time_ranges(now.into(), now)
                .unwrap()
        );
    }

    #[test]
    fn expired_range_does_not_block_later_ranges() {
        let config: GuildConfig = toml::from_str(
            r#"
            [[time_ranges]]
            name = "expired"
            start = "-7d"
            end = "2026-01-10"
            [[time_ranges]]
            name = "active"
            start = "-1d"
            "#,
        )
        .unwrap();
        let now: DateTime<Utc> = "2026-02-01T00:00:00Z".parse().unwrap();
        assert_eq!(config.in_time_ranges(now.into(), now), Ok(true));
    }

    #[test]
    fn fingerprint_changes_with_what_is_logged() {
        let fingerprint = |raw: &str| {
            let config: GuildConfig = toml::from_str(raw).unwrap();
            config.scan_fingerprint().unwrap()
        };
        let base = "[blacklist]\nusers = [1, 2, 3, 4, 5, 6, 7, 8]";
        for _ in 0..20 {
            assert_eq!(fingerprint(base), fingerprint(base));
        }
        // none of these affect which messages are logged
        for same in [
            "update_on_rescan = true",
            "[whitelist]\nusers = [1]",
            "[fields]\ninclude_content = true",
        ] {
            assert_eq!(fingerprint(same), fingerprint(""), "{same}");
        }
        for different in [
            base,
            "timezone = \"Asia/Tokyo\"",
            "filter_mode = \"Whitelist\"",
            "[filters]\ninclude_bots = true",
            "[[time_ranges]]\nname = \"a\"\nstart = \"-7d\"",
        ] {
            assert_ne!(fingerprint(different), fingerprint(""), "{different}");
        }
    }

    #[test]
    fn no_time_ranges_accepts_everything() {
        let now = Utc::now();
        assert!(
            GuildConfig::default()
                .in_time_ranges(now.into(), now)
                .unwrap()
        );
    }

    #[test]
    fn local_times_survive_toml_round_trip() {
        let config: GuildConfig = toml::from_str(
            r#"
            timezone = "Asia/Tokyo"
            [[time_ranges]]
            name = "a"
            start = "2026-01-01"
            end = "2026-02-01T09:30"
            "#,
        )
        .unwrap();
        let saved = toml::to_string(&config).unwrap();
        assert!(saved.contains("2026-02-01T09:30:00\""));
        assert_eq!(toml::from_str::<GuildConfig>(&saved).unwrap(), config);
    }

    #[test]
    fn unknown_timezone_is_rejected() {
        assert!(
            toml::from_str::<GuildConfig>(r#"timezone = "Mars/Base""#).is_err()
        );
    }
}
