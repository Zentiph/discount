//! The entrypoint for a discount-backed bot.

use std::{io::ErrorKind, sync::Arc};

use anyhow::Context;
use discount::{
    AppState, bot::Bot, config::global_config::GlobalConfig,
    db::manager::DbManager, logging,
};
use dotenvy::dotenv;
use envy::from_env;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serenity::{Client, all::GatewayIntents};
use tokio::signal;
use tracing::{error, info};

const GLOBAL_CFG_FILENAME: &str = "discount.toml";

/// The environment variables needed for a discount-backed bot to run.
///
/// # Fields
///
/// - `discord_token` (`SecretString`) - The token of the Discord bot.
#[derive(Debug, Deserialize)]
struct Environment {
    discord_token: SecretString,
}

/// Load the environment from .env and environment variables.
///
/// # Returns
///
/// - `anyhow::Result<Environment>` - The result of loading the environment.
///
/// # Errors
///
/// * IO errors when reading `.env``, if it exists.
/// * A malformed `.env`.
/// * Inability to parse any environment variables.
fn load_env() -> anyhow::Result<Environment> {
    match dotenv() {
        Ok(_) => {}
        // ignore load failures since variables
        // may be set through docker/systemd
        Err(dotenvy::Error::Io(err)) if err.kind() == ErrorKind::NotFound => {}
        Err(dotenvy::Error::LineParse(line, index)) => {
            anyhow::bail!(
                "Malformed .env file at index: {}: {}...",
                index,
                line.split("=").next().unwrap_or("")
            );
        }
        Err(err) => {
            return Err(anyhow::anyhow!("Failed to read .env file: {}", err));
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
/// * Inability to locate the config file.
/// * Inability to read/load the config file.
/// * Inability to parse the config file.
fn parse_config() -> anyhow::Result<GlobalConfig> {
    let global_cfg_raw = std::fs::read_to_string(GLOBAL_CFG_FILENAME)
        .with_context(|| {
            format!("Could not load global config file '{GLOBAL_CFG_FILENAME}'")
        })?;
    toml::from_str::<GlobalConfig>(&global_cfg_raw).with_context(|| {
        format!("Could not parse global config file '{GLOBAL_CFG_FILENAME}'")
    })
}

/// Listens for shutdown signals and runs the given action on shutdown.
///
/// # Arguments
///
/// - `on_shutdown` (`impl AsyncFnOnce(`) - The action to run on shutdown.
async fn shutdown_listener(on_shutdown: impl AsyncFnOnce()) {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install CTRL+C handler");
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
        _ = ctrl_c => on_shutdown().await,
        _ = terminate => on_shutdown().await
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
    info!("Environment: {env:?}"); // safe since token is a SecretString
    info!("Global config: {global_cfg:?}");

    let token = env.discord_token.expose_secret();
    if token.is_empty() {
        error!("No DISCORD_TOKEN environment variable");
        anyhow::bail!("No DISCORD_TOKEN environment variable");
    }

    let db_mgr = DbManager {};

    let state = Arc::new(AppState {
        global_config: global_cfg,
        db_manager: db_mgr,
    });

    let mut client = Client::builder(
        token,
        GatewayIntents::GUILDS
            | GatewayIntents::GUILD_MESSAGES
            | GatewayIntents::MESSAGE_CONTENT,
    )
    .event_handler(Bot { state })
    .await
    .with_context(|| "Failed to create client")?;

    let shard_manager = client.shard_manager.clone();
    let signal_handle = tokio::spawn(async move {
        shutdown_listener(|| async {
            info!("Shutting down gracefully...");
            shard_manager.shutdown_all().await
        })
        .await;
    });

    if let Err(e) = client.start().await {
        error!("Failed to start client: {e}");
        return Err(e.into());
    }

    let _ = signal_handle.await;

    Ok(())
}
