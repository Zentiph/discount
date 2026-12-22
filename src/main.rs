//! The entrypoint for a discount-backed bot.

use std::process::exit;

use discount::bot::Bot;
use dotenvy::dotenv;
use envy::from_env;
use serde::Deserialize;
use serenity::{Client, all::GatewayIntents};
use tracing::error;
use tracing_subscriber::EnvFilter;

/// The environment variables needed for a discount-backed bot to run.
///
/// # Fields
///
/// - `discord_token` (`String`) - The token of the Discord bot.
/// - `db_directory_path` (`Option<String>`) - The path to the directory where the bot's DBs are stored.
#[derive(Debug, Deserialize)]
struct Environment {
    discord_token: String,
    _db_directory_path: Option<String>,
}

/// Runs the bot backend.
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    dotenv()?;
    let env = from_env::<Environment>()?;

    let token = env.discord_token;
    if token.is_empty() {
        error!("No Discord token provided");
        exit(1);
    }

    let mut client = Client::builder(&token, GatewayIntents::all())
        .event_handler(Bot {})
        .await
        .expect("Failed to create client");

    if let Err(e) = client.start().await {
        error!("Failed to start client: {e}")
    }

    Ok(())
}
