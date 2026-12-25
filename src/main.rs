//! The entrypoint for a discount-backed bot.

use std::{process::exit, sync::Arc};

use discount::{
    bot::Bot, config::global_config::GlobalConfig, db::manager::DbManager,
    logging,
};
use dotenvy::dotenv;
use envy::from_env;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serenity::{
    Client,
    all::{GatewayIntents, Http},
};
use tracing::{error, info};

const GLOBAL_CFG_FILENAME: &str = "discount.toml";

/// The global app state, which can be passed to handlers.
///
/// # Fields
///
/// - `global_config` (`Arc<GlobalConfig>`) - The global configuration.
/// - `db_manager` (`Arc<DbManager>`) - The global database manager.
/// - `http` (`Arc<Http>`) - The global HTTP client.
#[derive(Clone)]
struct AppState {
    global_config: Arc<GlobalConfig>,
    db_manager: Arc<DbManager>,
    http: Arc<Http>,
}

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
    dotenv().expect("Could not find .env file");
    let env = from_env::<Environment>().expect("Could not parse .env file");

    let global_cfg_raw = std::fs::read_to_string(GLOBAL_CFG_FILENAME)
        .unwrap_or_else(|_| {
            panic!("Could not find global config file '{GLOBAL_CFG_FILENAME}'")
        });
    // TODO: better errors that explain exactly what's wrong in the TOML
    let global_cfg = toml::from_str::<GlobalConfig>(&global_cfg_raw)
        .unwrap_or_else(|_| {
            panic!("Could not parse global config file '{GLOBAL_CFG_FILENAME}' (likely due to invalid formatting or values)")
        });

    logging::config_logging(global_cfg.log_level, global_cfg.log_file.clone());
    info!("Environment: {env:?}"); // safe since token is a SecretString
    info!("Global config: {global_cfg:?}");

    let db_mgr = DbManager {};

    let token = env.discord_token.expose_secret();
    if token.is_empty() {
        error!("No Discord token provided");
        exit(1);
    }

    let mut client = Client::builder(token, GatewayIntents::all())
        .event_handler(Bot {})
        .await
        .expect("Failed to create client");

    let _app_state = AppState {
        global_config: Arc::new(global_cfg),
        db_manager: Arc::new(db_mgr),
        http: Arc::clone(&client.http),
    };

    if let Err(e) = client.start().await {
        error!("Failed to start client: {e}")
    }

    Ok(())
}
