//! Global configuration.

use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};
use tracing::Level;

use crate::config::guild_config::GuildConfig;

/// A representation of the global configuration.
///
/// # Fields
///
/// - `data_directory_path` (`String`) - The directory where DBs are stored.
/// - `default_guild_config` (`GuildConfig`) - The default config options to use for guilds.
/// - `log_file` (`Option<String>`) - The file to write logs to, if any.
/// - `log_level` (`LevelFilter`) - The base log level.
#[serde_as]
#[derive(Serialize, Deserialize, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct GlobalConfig {
    pub data_directory_path: String,

    pub default_guild_config: GuildConfig,

    pub log_file: Option<String>,
    #[serde_as(as = "DisplayFromStr")]
    pub log_level: Level,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            data_directory_path: "./data/".to_string(),
            default_guild_config: GuildConfig::default(),
            log_file: None,
            log_level: Level::INFO,
        }
    }
}
