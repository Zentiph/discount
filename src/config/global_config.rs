//! Global configuration.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};
use tracing::Level;

use crate::config::guild_config::GuildConfig;

/// A representation of the global configuration.
///
/// # Fields
///
/// - `data_directory_path` (`PathBuf`) - The directory where DBs are stored.
/// - `default_guild_config` (`GuildConfig`) - The default config options to use for guilds.
/// - `log_directory` (`Option<PathBuf>`) - The directory to write logs in, if any.
/// - `log_level` (`Level`) - The base log level.
#[serde_as]
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct GlobalConfig {
    pub data_directory_path: PathBuf,

    pub default_guild_config: GuildConfig,

    pub log_directory: Option<PathBuf>,
    #[serde_as(as = "DisplayFromStr")]
    pub log_level: Level,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            data_directory_path: "./data/".into(),
            default_guild_config: GuildConfig::default(),
            log_directory: None,
            log_level: Level::INFO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_string_parses_to_defaults() {
        assert_eq!(
            toml::from_str::<GlobalConfig>("").unwrap(),
            GlobalConfig::default()
        );
    }

    #[test]
    fn shipped_config_example_parses() {
        let example = include_str!("../../discount.toml");
        assert!(toml::from_str::<GlobalConfig>(example).is_ok());
    }

    #[test]
    fn unknown_top_level_keys_are_rejected() {
        let valid = r#"
            log_directory = "./logs/"
        "#;
        assert!(toml::from_str::<GlobalConfig>(valid).is_ok());

        let invalid = r#"
            unknown_key = "hi"
        "#;
        assert!(toml::from_str::<GlobalConfig>(invalid).is_err());
    }

    #[test]
    fn unknown_default_config_key_is_rejected() {
        // let valid = r#"
        //     [default_guild_config]
        //     TODO: add when GuildConfig gets fields
        // "#;
        // assert!(toml::from_str::<GlobalConfig>(valid).is_ok())
        let invalid = r#"
            [default_guild_config]
            unknown_key = "hi"
        "#;
        assert!(toml::from_str::<GlobalConfig>(invalid).is_err());
    }

    #[test]
    fn invalid_log_level_is_rejected() {
        let valids = ["Trace", "Debug", "Info", "Warn", "Error"];
        for valid in valids {
            assert!(
                toml::from_str::<GlobalConfig>(&format!(
                    "log_level = \"{valid}\""
                ))
                .is_ok()
            );
        }

        let invalid = "log_level = \"Fatal\"";
        assert!(toml::from_str::<GlobalConfig>(invalid).is_err());
    }
}
