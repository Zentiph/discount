use crate::{config::global_config::GlobalConfig, db::manager::DbManager};

pub mod bot;
pub mod config;
pub mod db;
pub mod filters;
pub mod logging;

/// The global app state, which can be passed to handlers.
///
/// # Fields
///
/// - `global_config` (`GlobalConfig`) - The global configuration.
/// - `db_manager` (`DbManager`) - The global database manager.
#[derive(Debug)]
pub struct AppState {
    pub global_config: GlobalConfig,
    pub db_manager: DbManager,
}
