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
/// - `log_level` (`LevelFilter`) - The base log level.
/// - `default_guild_config` (`GuildConfig`) - The default config options to use for guilds.
#[serde_as]
#[derive(Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct GlobalConfig {
    data_directory_path: String,

    #[serde_as(as = "DisplayFromStr")]
    log_level: Level,

    default_guild_config: GuildConfig,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            data_directory_path: "./data/".to_string(),
            log_level: Level::INFO,
            default_guild_config: GuildConfig::default(),
        }
    }
}
