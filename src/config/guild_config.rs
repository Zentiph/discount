//! Per-guild configuration.

use std::collections::HashSet;

use chrono::{DateTime, Duration, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serenity::all::{ChannelId, RoleId, UserId};

/// A raw version of a `TimeRange` with no validation.
///
/// Used as an intermediate in serde deserialization.
///
/// # Fields
///
/// - `name` (`String`) - The name of the time range.
/// - `start` (`Option<String>`) - The start of the span.
/// - `end` (`Option<String>`) - The end of the span.
#[derive(Deserialize)]
struct RawTimeRange {
    name: String,
    start: Option<String>,
    end: Option<String>,
}

/// A range of time to look for data in.
///
/// # Fields
///
/// - `name` (`String`) - The name of the time span.
/// - `start` (`Option<DateTime<Utc>>`) - The start of the span (or `None` for no limit).
/// - `end` (`Option<DateTime<Utc>>`) - The end of the span (or `None` for no limit).
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(try_from = "RawTimeRange")]
pub struct TimeRange {
    name: String,

    #[serde(default)]
    start: Option<DateTime<Utc>>,

    #[serde(default)]
    end: Option<DateTime<Utc>>,
}
impl TimeRange {
    /// Create a new `TimeRange`.
    ///
    /// # Arguments
    ///
    /// - `name` (`&str`) - The name to describe the range.
    /// - `start` (`Option<DateTime<Utc>>`) - The start date, or `None` for no limit.
    /// - `end` (`Option<DateTime<Utc>>`) - The end date, or `None` for no limit.
    ///
    /// # Returns
    ///
    /// - `Result<Self, String>` - The the result of creating the `TimeRange`.
    ///
    /// # Errors
    ///
    /// * If the end date is sooner than the start date.
    fn new(
        name: &str,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
    ) -> Result<Self, String> {
        if let Some(start_time) = start
            && let Some(end_time) = end
            && (end_time - start_time) < TimeDelta::zero()
        {
            return Err(format!(
                "A time range cannot have its end date before its start date (start: {start_time}, end: {end_time}"
            ));
        }
        Ok(Self {
            name: String::from(name),
            start,
            end,
        })
    }

    /// Parse a `chrono::DateTime` from an input string.
    ///
    /// Allows for absolute or relative times.
    ///
    /// # Arguments
    ///
    /// - `input` (`&str`) - The datetime string to parse.
    ///
    /// # Returns
    ///
    /// - `Result<DateTime<Utc>, String>` - The result of parsing.
    ///
    /// # Errors
    ///
    /// * If the datetime string is invalid.
    fn parse_datetime(input: &str) -> Result<DateTime<Utc>, String> {
        let trimmed = input.trim();

        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Ok(dt.with_timezone(&Utc));
        }

        let (is_negative, duration_str) =
            if let Some(rest) = trimmed.strip_prefix('-') {
                (true, rest)
            } else if let Some(rest) = trimmed.strip_prefix('+') {
                (false, rest)
            } else {
                (false, trimmed)
            };

        if let Ok(std_dur) = humantime::parse_duration(duration_str) {
            let delta =
                Duration::from_std(std_dur).map_err(|e| e.to_string())?;
            return Ok(if is_negative {
                Utc::now() - delta
            } else {
                Utc::now() + delta
            });
        }

        Err(format!("Unrecognized date or duration: '{input}'"))
    }

    /// Parse a `TimeRange` from datetime strings.
    ///
    /// Allows for absolute or relative times.
    ///
    /// # Arguments
    ///
    /// - `name` (`&str`) - The name describing the time range.
    /// - `start` (`Option<&str>`) - The start date, or `None` for no limit.
    /// - `end` (`Option<&str>`) - The end date, or `None` for no limit.
    ///
    /// # Returns
    ///
    /// - `Result<TimeRange, String>` - The result of creating the `TimeRange`.
    ///
    /// # Errors
    ///
    /// * If parsing a datetime string fails.
    /// * If the end time is before the start time.
    pub fn parse(
        name: &str,
        start: Option<&str>,
        end: Option<&str>,
    ) -> Result<TimeRange, String> {
        let (start_dt, end_dt) = (
            start.map(Self::parse_datetime).transpose()?,
            end.map(Self::parse_datetime).transpose()?,
        );
        Self::new(name, start_dt, end_dt)
    }
}
impl TryFrom<RawTimeRange> for TimeRange {
    type Error = String;

    fn try_from(value: RawTimeRange) -> Result<Self, Self::Error> {
        TimeRange::parse(
            &value.name,
            value.start.as_deref(),
            value.end.as_deref(),
        )
    }
}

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

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct GuildConfig {
    pub enabled: bool,

    pub time_ranges: Vec<TimeRange>,
    pub filter_mode: FilterMode,
    // save separate rulesets for blacklist and whitelist so swapping doesn't
    // lose config options
    pub blacklist: RuleSet,
    pub whitelist: RuleSet,
}

impl Default for GuildConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            time_ranges: Vec::default(),
            filter_mode: FilterMode::Blacklist,
            blacklist: RuleSet::default(),
            whitelist: RuleSet::default(),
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
