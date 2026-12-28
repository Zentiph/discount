//! Logging utilities.

use std::path::Path;

use anyhow::Context;
use tracing::{Level, debug};
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::{
    EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt,
};

// TODO: per-guild logging that logs to a .log in the data/ folder next to the
//       related DB file, so one guild's errors don't ruin/muddy other jobs
//       or logs

/// Configures the global logging options.
///
/// # Arguments
///
/// - `log_level` (`Level`) - The minimum logging level to use for `discount` logs.
/// - `log_directory` (`Option<&Path>`) - The directory to write log files to.
///
/// # Returns
///
/// - `anyhow::Result<Option<WorkerGuard>>` - The result of configuring the logging options. If `Ok(Some)`, the WorkerGuard should be kept alive to ensure non-blocking writing works properly.
///
/// # Errors
///
/// * Inability to open a log file.
pub fn config_logging(
    log_level: Level,
    log_directory: Option<&Path>,
) -> anyhow::Result<Option<WorkerGuard>> {
    let mut layers = vec![fmt::layer().boxed()];
    let mut guard = None;

    if let Some(dir) = log_directory {
        let appender = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix("discount")
            .filename_suffix("log")
            .max_log_files(7)
            .build(dir)
            .with_context(|| {
                format!("Failed to open log file in '{}'", dir.display())
            })?;
        let (writer, worker_guard) = tracing_appender::non_blocking(appender);
        guard = Some(worker_guard);

        layers.push(
            fmt::layer()
                .with_writer(writer)
                .with_target(true)
                .with_file(true)
                .with_line_number(true)
                .with_ansi(false)
                .boxed(),
        );
    }

    tracing_subscriber::registry()
        // set all other crate levels to warn; use log_level just for discount
        .with(EnvFilter::new(format!("warn,discount={log_level}")))
        .with(layers)
        .init();
    debug!(
        "Logging config: log_level={log_level}, log_directory={log_directory:?}"
    );

    Ok(guard)
}
