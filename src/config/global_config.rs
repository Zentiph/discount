//! Global configuration.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    str::FromStr,
};

use serde::{Deserialize, de::Error};
use serde_with::{DisplayFromStr, serde_as};
use serenity::all::GuildId;
use toml::{Table, Value};
use tracing::Level;

use crate::config::guild_config::GuildConfig;

/// The global config file, before guild configs are filled in with defaults.
///
/// See `GlobalConfig` for the fields.
#[serde_as]
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawGlobalConfig {
    data_directory_path: PathBuf,
    default_guild_config: GuildConfig,
    guilds: BTreeMap<String, GuildConfig>,
    log_directory: Option<PathBuf>,
    #[serde_as(as = "DisplayFromStr")]
    log_level: Level,
    site_url: Option<String>,
}
impl Default for RawGlobalConfig {
    fn default() -> Self {
        let config = GlobalConfig::default();
        Self {
            data_directory_path: config.data_directory_path,
            default_guild_config: config.default_guild_config,
            guilds: BTreeMap::new(),
            log_directory: config.log_directory,
            log_level: config.log_level,
            site_url: config.site_url,
        }
    }
}

/// A representation of the global configuration.
///
/// Parse it from TOML with `str::parse`.
///
/// # Fields
///
/// - `data_directory_path` (`PathBuf`) - The directory where DBs are stored.
/// - `default_guild_config` (`GuildConfig`) - The default config options to use for guilds.
/// - `guilds` (`HashMap<GuildId, GuildConfig>`) - The configs of guilds with their own settings. Anything they don't set comes from `default_guild_config`.
/// - `log_directory` (`Option<PathBuf>`) - The directory to write logs in, if any.
/// - `log_level` (`Level`) - The base log level.
/// - `site_url` (`Option<String>`) - The address of the site to link to in `/wrapped`, if any.
#[derive(PartialEq, Eq, Debug)]
pub struct GlobalConfig {
    pub data_directory_path: PathBuf,

    pub default_guild_config: GuildConfig,
    pub guilds: HashMap<GuildId, GuildConfig>,

    pub log_directory: Option<PathBuf>,
    pub log_level: Level,

    pub site_url: Option<String>,
}
impl GlobalConfig {
    /// Get the config to use for a guild.
    ///
    /// # Arguments
    ///
    /// - `guild` (`GuildId`) - The guild.
    ///
    /// # Returns
    ///
    /// - `&GuildConfig` - The guild's own config, or the default one if it has none.
    pub fn guild_config(&self, guild: GuildId) -> &GuildConfig {
        self.guilds
            .get(&guild)
            .unwrap_or(&self.default_guild_config)
    }
}
impl FromStr for GlobalConfig {
    type Err = toml::de::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // this validates every guild config on its own first, since errors from
        // here can show the line they're on
        let raw: RawGlobalConfig = toml::from_str(s)?;

        // which settings were left out is only known from the plain table
        let table: Table = toml::from_str(s)?;
        let defaults = table.get("default_guild_config");
        let mut guilds = HashMap::new();
        for key in raw.guilds.keys() {
            let id =
                key.parse().ok().filter(|&id| id != 0).ok_or_else(|| {
                    Self::Err::custom(format!(
                        "Invalid guild ID '{key}' in [guilds.{key}]"
                    ))
                })?;

            let mut merged =
                defaults.cloned().unwrap_or(Value::Table(Table::new()));
            merge(&mut merged, &table["guilds"][key]);
            let config = merged.try_into().map_err(|e| {
                Self::Err::custom(format!("Invalid [guilds.{key}]: {e}"))
            })?;
            guilds.insert(GuildId::new(id), config);
        }

        Ok(Self {
            data_directory_path: raw.data_directory_path,
            default_guild_config: raw.default_guild_config,
            guilds,
            log_directory: raw.log_directory,
            log_level: raw.log_level,
            site_url: raw.site_url,
        })
    }
}
impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            data_directory_path: "./data/".into(),
            default_guild_config: GuildConfig::default(),
            guilds: HashMap::new(),
            log_directory: None,
            log_level: Level::INFO,
            site_url: None,
        }
    }
}

/// Merge TOML values, with those in `overrides` taking priority.
///
/// Tables are merged key by key. Anything else is replaced, including arrays.
fn merge(base: &mut Value, overrides: &Value) {
    match (base, overrides) {
        (Value::Table(base), Value::Table(overrides)) => {
            for (key, value) in overrides {
                match base.get_mut(key) {
                    Some(existing) => merge(existing, value),
                    None => {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (base, overrides) => *base = overrides.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_string_parses_to_defaults() {
        assert_eq!(
            "".parse::<GlobalConfig>().unwrap(),
            GlobalConfig::default()
        );
    }

    #[test]
    fn shipped_config_example_parses() {
        let example = include_str!("../../discount.toml");
        assert!(example.parse::<GlobalConfig>().is_ok());
    }

    #[test]
    fn unknown_top_level_keys_are_rejected() {
        let valid = r#"
            log_directory = "./logs/"
        "#;
        assert!(valid.parse::<GlobalConfig>().is_ok());

        let invalid = r#"
            unknown_key = "hi"
        "#;
        assert!(invalid.parse::<GlobalConfig>().is_err());
    }

    #[test]
    fn unknown_default_config_key_is_rejected() {
        let valid = r#"
            [default_guild_config]
            enabled = true
        "#;
        assert!(valid.parse::<GlobalConfig>().is_ok());

        let invalid = r#"
            [default_guild_config]
            unknown_key = "hi"
        "#;
        assert!(invalid.parse::<GlobalConfig>().is_err());
    }

    #[test]
    fn guild_settings_fall_back_to_defaults() {
        let config: GlobalConfig = r#"
            [default_guild_config]
            timezone = "Asia/Tokyo"
            update_on_rescan = true
            [default_guild_config.filters]
            include_bots = true
            minimum_message_length = 5
            [default_guild_config.blacklist]
            users = [1, 2]
            channels = [3]

            [guilds.123456789012345678]
            timezone = "America/New_York"
            [guilds.123456789012345678.filters]
            minimum_message_length = 0
            [guilds.123456789012345678.blacklist]
            users = [9]
        "#
        .parse()
        .unwrap();

        // unset settings come from the defaults, even within a section, and
        // lists are replaced. setting something to its built-in default counts
        let expected: GuildConfig = toml::from_str(
            r#"
            timezone = "America/New_York"
            update_on_rescan = true
            [filters]
            include_bots = true
            minimum_message_length = 0
            [blacklist]
            users = [9]
            channels = [3]
            "#,
        )
        .unwrap();
        let guild = GuildId::new(123456789012345678);
        assert_eq!(config.guild_config(guild), &expected);

        assert_eq!(
            config.guild_config(GuildId::new(1)),
            &config.default_guild_config
        );
    }

    #[test]
    fn guild_config_works_without_defaults() {
        let config: GlobalConfig =
            "[guilds.1]\nenabled = false".parse().unwrap();
        let expected = GuildConfig {
            enabled: false,
            ..Default::default()
        };
        assert_eq!(config.guild_config(GuildId::new(1)), &expected);
    }

    #[test]
    fn invalid_guilds_are_rejected() {
        for key in ["0", "-1", "abc", "99999999999999999999"] {
            let raw = format!("[guilds.{key}]\nenabled = true");
            let err = raw.parse::<GlobalConfig>().unwrap_err();
            assert!(err.to_string().contains(key), "{err}");
        }

        // errors inside of a guild's config show where they are
        let err = "[guilds.1.filters]\nunknown_key = 1"
            .parse::<GlobalConfig>()
            .unwrap_err();
        assert!(err.to_string().contains("line 2"), "{err}");
    }

    #[test]
    fn invalid_log_level_is_rejected() {
        let valids = ["Trace", "Debug", "Info", "Warn", "Error"];
        for valid in valids {
            assert!(
                format!("log_level = \"{valid}\"")
                    .parse::<GlobalConfig>()
                    .is_ok()
            );
        }

        let invalid = "log_level = \"Fatal\"";
        assert!(invalid.parse::<GlobalConfig>().is_err());
    }
}
