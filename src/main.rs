//! The entrypoint for a discount-backed bot.

use std::{process::exit, sync::Arc};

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

/// Runs the bot backend.
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // load .env file
    // ignore load failures since variables may be set through docker/systemd
    let _ = dotenv();

    let env = from_env::<Environment>()
        .with_context(|| "Could not parse environment")?;

    let global_cfg_raw = std::fs::read_to_string(GLOBAL_CFG_FILENAME)
        .with_context(|| {
            format!("Could not load global config file '{GLOBAL_CFG_FILENAME}'")
        })?;
    let global_cfg = toml::from_str::<GlobalConfig>(&global_cfg_raw)
        .with_context(|| {
            format!(
                "Could not parse global config file '{GLOBAL_CFG_FILENAME}'"
            )
        })?;

    logging::config_logging(global_cfg.log_level, global_cfg.log_file.clone());
    info!("Environment: {env:?}"); // safe since token is a SecretString
    info!("Global config: {global_cfg:?}");

    let token = env.discord_token.expose_secret();
    if token.is_empty() {
        error!("No DISCORD_TOKEN environment variable");
        exit(1);
    }

    let db_mgr = DbManager {};

    let state = AppState {
        global_config: Arc::new(global_cfg),
        db_manager: Arc::new(db_mgr),
    };

    let mut client = Client::builder(token, GatewayIntents::all())
        .event_handler(Bot::new(state))
        .await
        .with_context(|| "Failed to create client")?;

    if let Err(e) = client.start().await {
        error!("Failed to start client: {e}");
        return Err(e.into());
    }

    Ok(())
}
