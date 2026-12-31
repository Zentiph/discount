use std::sync::Arc;

use crate::{
    config::global_config::GlobalConfig,
    db::{manager::DbManager, writer::GuildWriters},
    scan::Scanner,
    wrapped::WrappedLinks,
};

pub mod bot;
pub mod config;
pub mod db;
pub mod extract;
pub mod filters;
pub mod logging;
pub mod scan;
pub mod structure;
pub mod wrapped;

/// The global app state, which can be passed to handlers.
///
/// # Fields
///
/// - `global_config` (`GlobalConfig`) - The global configuration.
/// - `db_manager` (`Arc<DbManager>`) - The global database manager.
/// - `writers` (`GuildWriters`) - Writes live changes to the databases.
/// - `scanner` (`Scanner`) - Scans message history.
/// - `wrapped` (`Option<WrappedLinks>`) - Makes links to users' wrapped, if there's a site for it.
#[derive(Debug)]
pub struct AppState {
    pub global_config: GlobalConfig,
    pub db_manager: Arc<DbManager>,
    pub writers: GuildWriters,
    pub scanner: Scanner,
    pub wrapped: Option<WrappedLinks>,
}
