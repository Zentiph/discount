//! Per-guild configuration.

use std::collections::HashSet;

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serenity::all::{ChannelId, RoleId, UserId};
use thiserror::Error;

/// An error that may occur from creating/using `TimeRange`s.
///
/// # Variants
///
/// - `EndBeforeStart(DateTime<Utc>, DateTime<Utc>)` - A specified end date is sooner than a specified start date.
#[derive(Debug, Error)]
pub enum TimeRangeError {
    #[error("End date cannot be sooner than start date (start: {0}; end: {1})")]
    EndBeforeStart(DateTime<Utc>, DateTime<Utc>),
}

/// A range of time to look for data in.
///
/// # Fields
///
/// - `name` (`String`) - The name of the time span.
/// - `start` (`Option<DateTime<Utc>>`) - The start of the span (or `None` for no limit).
/// - `end` (`Option<DateTime<Utc>>`) - The end of the span (or `None` for no limit).
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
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
    /// - `name` (`String`) - The name to describe the range.
    /// - `start` (`Option<DateTime<Utc>>`) - The start date, or `None` for no limit.
    /// - `end` (`Option<DateTime<Utc>>`) - The end date, or `None` for no limit.
    ///
    /// # Returns
    ///
    /// - `Result<Self, TimeRangeError>` - The the result of creating the `TimeRange`.
    ///
    /// # Errors
    ///
    /// * If the end date is sooner than the start date.
    fn new(
        // TODO: make serde go through new()
        name: String,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
    ) -> Result<Self, TimeRangeError> {
        if let Some(start_time) = start
            && let Some(end_time) = end
            && (end_time - start_time) < TimeDelta::zero()
        {
            return Err(TimeRangeError::EndBeforeStart(start_time, end_time));
        }
        Ok(Self { name, start, end })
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
