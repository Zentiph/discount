//! The entrypoint for a discount-backed bot.

use std::{io::ErrorKind, sync::Arc};

use anyhow::Context;
use chrono::Utc;
use discount::{
    AppState,
    bot::Bot,
    config::global_config::GlobalConfig,
    db::{manager::DbManager, writer::GuildWriters},
    logging,
    scan::Scanner,
    wrapped::WrappedLinks,
};
use dotenvy::dotenv;
use envy::from_env;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serenity::{Client, all::GatewayIntents};
use tokio::signal;
use tracing::{debug, error, info, warn};

// TODO: track other guild data optionally like members and their data

const GLOBAL_CFG_FILENAME: &str = "discount.toml";

/// The environment variables needed for a discount-backed bot to run.
///
/// # Fields
///
/// - `discord_token` (`SecretString`) - The token of the Discord bot.
/// - `wrapped_secret` (`Option<SecretString>`) - The secret to make `/wrapped` links with. Only needed along with `site_url`.
#[derive(Debug, Deserialize)]
struct Environment {
    discord_token: SecretString,
    wrapped_secret: Option<SecretString>,
}

/// Load the environment from .env and environment variables.
///
/// # Returns
///
/// - `anyhow::Result<Environment>` - The result of loading the environment.
///
/// # Errors
///
/// * IO errors when reading `.env`, if it exists.
/// * A malformed `.env`.
/// * Inability to parse any environment variables.
fn load_env() -> anyhow::Result<Environment> {
    match dotenv() {
        Ok(_) => {}
        // ignore load failures since variables
        // may be set through docker/systemd
        Err(dotenvy::Error::Io(err)) if err.kind() == ErrorKind::NotFound => {}
        Err(dotenvy::Error::LineParse(_, index)) => {
            anyhow::bail!("Malformed .env file at index {}", index,);
        }
        Err(err) => {
            anyhow::bail!("Failed to read .env file: {}", err);
        }
    }

    from_env::<Environment>().with_context(|| "Could not parse environment")
}

/// Parse the global config.
///
/// # Returns
///
/// - `anyhow::Result<GlobalConfig>` - The result of parsing.
///
/// # Errors
///
/// * Inability to read/load the config file.
/// * Inability to parse the config file.
fn parse_config() -> anyhow::Result<GlobalConfig> {
    let global_cfg_raw = match std::fs::read_to_string(GLOBAL_CFG_FILENAME) {
        Ok(raw) => raw,
        // config file is optional, so fall back to defaults
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Ok(GlobalConfig::default());
        }
        Err(err) => {
            return Err(err).with_context(|| {
                format!(
                    "Could not load global config file '{GLOBAL_CFG_FILENAME}'"
                )
            });
        }
    };

    global_cfg_raw.parse::<GlobalConfig>().with_context(|| {
        format!("Could not parse global config file '{GLOBAL_CFG_FILENAME}'")
    })
}

/// Waits for a shutdown signal (Ctrl+C or SIGTERM).
async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("Failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {}
    }
}

/// Runs the bot backend.
///
/// # Returns
///
/// - `anyhow::Result<()>` - The result of running the bot.
///
/// # Errors
///
/// Any potential error that occurs from running the bot, which are propagated
/// and displayed on program crash.
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let env = load_env()?;
    let global_cfg = parse_config()?;

    let _log_guard = logging::config_logging(
        global_cfg.log_level,
        global_cfg.log_directory.as_deref(),
    )?;
    debug!("Environment: {env:?}"); // safe since these are SecretStrings
    debug!("Global config: {global_cfg:?}");

    let now = Utc::now();
    global_cfg
        .default_guild_config
        .warn_unusable_time_ranges("default_guild_config", now);
    for (id, config) in &global_cfg.guilds {
        config.warn_unusable_time_ranges(&format!("guilds.{id}"), now);
    }

    let token = env.discord_token.expose_secret();
    if token.is_empty() {
        error!("No DISCORD_TOKEN environment variable");
        anyhow::bail!("No DISCORD_TOKEN environment variable");
    }

    let secret = env
        .wrapped_secret
        .filter(|secret| !secret.expose_secret().is_empty());
    let wrapped = match (&global_cfg.site_url, secret) {
        (Some(url), Some(secret)) => Some(
            WrappedLinks::new(url, secret)
                .map_err(anyhow::Error::msg)
                .with_context(|| "Could not set up /wrapped")
                .inspect_err(|e| error!("{e:#}"))?,
        ),
        (Some(_), None) => {
            warn!("/wrapped is off, since WRAPPED_SECRET isn't set");
            None
        }
        (None, _) => None,
    };

    let db_mgr = Arc::new(DbManager::new(&global_cfg.data_directory_path));

    let state = Arc::new(AppState {
        global_config: global_cfg,
        writers: GuildWriters::new(Arc::clone(&db_mgr)),
        db_manager: db_mgr,
        scanner: Scanner::default(),
        wrapped,
    });

    let mut client = Client::builder(
        token,
        GatewayIntents::GUILDS
            | GatewayIntents::GUILD_MESSAGES
            | GatewayIntents::GUILD_MESSAGE_REACTIONS
            | GatewayIntents::MESSAGE_CONTENT,
    )
    .event_handler(Bot {
        state: Arc::clone(&state),
    })
    .await
    .with_context(|| "Failed to create client")?;

    let shard_manager = Arc::clone(&client.shard_manager);
    let result = tokio::select! {
        result = client.start() => {
            result.inspect_err(|e| error!("Client error on start: {e}"))
        }
        () = shutdown_signal() => {
            info!("Shutting down gracefully...");
            shard_manager.shutdown_all().await;
            Ok(())
        }
    };
    state.scanner.stop_all().await;
    state.writers.close_all().await;
    state.db_manager.close_all().await;

    Ok(result?)
}
