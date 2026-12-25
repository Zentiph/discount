use std::sync::Arc;

use crate::{config::global_config::GlobalConfig, db::manager::DbManager};

pub mod bot;
pub mod config;
pub mod db;
pub mod logging;

/// The global app state, which can be passed to handlers.
///
/// # Fields
///
/// - `global_config` (`Arc<GlobalConfig>`) - The global configuration.
/// - `db_manager` (`Arc<DbManager>`) - The global database manager.
#[derive(Clone, Debug)]
pub struct AppState {
    pub global_config: Arc<GlobalConfig>,
    pub db_manager: Arc<DbManager>,
}
