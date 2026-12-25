//! Logging utilities.

use std::fs::OpenOptions;

use tracing::{Level, info, level_filters::LevelFilter};
use tracing_subscriber::{
    Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt,
};

// TODO: per-guild logging that logs to a .log in the data/ folder next to the
//       related DB file, so one guild's errors don't ruin/muddy other jobs
//       or logs

/// Configures logging options.
///
/// # Arguments
///
/// - `log_level` (`Level`) - The base log level.
/// - `log_file` (`Option<String>`) - The file to write logs to, if any.
///
/// # Panics
///
/// Panics if the log file cannot be opened.
pub fn config_logging(log_level: Level, log_file: Option<String>) {
    let mut layers = vec![fmt::layer().boxed()];

    if let Some(existing_log_file) = log_file.clone() {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(existing_log_file)
            .expect("Failed to open log file");
        layers.push(
            fmt::layer()
                .with_writer(file)
                .with_target(true)
                .with_file(true)
                .with_line_number(true)
                .with_ansi(false)
                .boxed(),
        );
    }

    tracing_subscriber::registry()
        .with(LevelFilter::from_level(log_level))
        .with(layers)
        .init();
    info!("Logging config: log_level={log_level}, log_file={log_file:?}");
}
