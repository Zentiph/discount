//! Global configuration.

use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};
use tracing::level_filters::LevelFilter;

use crate::config::guild_config::GuildConfig;

/// The default factory for the data directory path.
///
/// # Returns
///
/// - `Option<String>` - A `Some` containing the `String` `"./data/"`.
fn default_data_directory_path() -> Option<String> {
    Some("./data/".to_string())
}

/// The default factory for the logging level.
///
/// # Returns
///
/// - `LevelFilter` - `tracing::level_filters::LevelFilter::INFO`.
fn default_log_level() -> LevelFilter {
    LevelFilter::INFO
}

/// A representation of the global configuration.
///
/// # Fields
///
/// - `#[serde(default = "default_data_directory_path")] data_directory_path` (`Option<String>`) - The directory where DBs are stored.
/// - `#[serde_as(as = "DisplayFromStr")] #[serde(default = "default_log_level")] log_level` (`LevelFilter`) - The base log level.
/// - `#[serde(default)] default_guild_config` (`GuildConfig`) - The default config options to use for guilds.
#[serde_as]
#[derive(Serialize, Deserialize, Debug)]
pub struct GlobalConfig {
    #[serde(default = "default_data_directory_path")]
    data_directory_path: Option<String>,

    #[serde_as(as = "DisplayFromStr")]
    #[serde(default = "default_log_level")]
    log_level: LevelFilter,

    #[serde(default)]
    default_guild_config: GuildConfig,
}
