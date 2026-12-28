//! Per-guild configuration.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serenity::all::{ChannelId, RoleId, UserId};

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

    // TODO: TimeRange
    // pub time_ranges: Vec<TimeRange>,
    pub filter_mode: FilterMode,
    pub rules: RuleSet,
}

impl Default for GuildConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            filter_mode: FilterMode::Blacklist,
            rules: RuleSet::default(),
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
