//! The entrypoint for a discount-backed bot.

use std::process::exit;

use discount::{bot::Bot, logging};
use dotenvy::dotenv;
use envy::from_env;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serenity::{Client, all::GatewayIntents};
use tracing::{error, info};

/// The environment variables needed for a discount-backed bot to run.
///
/// # Fields
///
/// - `discord_token` (`SecretString`) - The token of the Discord bot.
/// - `debug` (`Option<bool>`) - Whether to run the bot in debug mode (for verbose logging).
/// - `data_directory_path` (`Option<String>`) - An optional path to override the directory where the bot's DBs are stored.
/// - `log_file_path` (`Option<String>`) - An optional path to write logs to.
#[derive(Debug, Deserialize)]
struct Environment {
    discord_token: SecretString,
    debug: Option<bool>,
    data_directory_path: Option<String>,
    log_file: Option<String>,
}

/// Runs the bot backend.
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv()?;
    let env = from_env::<Environment>()?;

    // TODO: remove this once data_directory_path is used
    let _temp_issue_avoidance = env.data_directory_path.clone();

    logging::config_logging(env.debug.unwrap_or(false), env.log_file.clone());

    info!("Environment: {env:?}");

    let token = env.discord_token.expose_secret();
    if token.is_empty() {
        error!("No Discord token provided");
        exit(1);
    }

    let mut client = Client::builder(token, GatewayIntents::all())
        .event_handler(Bot {})
        .await
        .expect("Failed to create client");

    if let Err(e) = client.start().await {
        error!("Failed to start client: {e}")
    }

    Ok(())
}
