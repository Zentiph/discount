//! Logging utilities.

use std::{env, fs::OpenOptions};

use tracing::{info, level_filters::LevelFilter};
use tracing_subscriber::{
    EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt,
};

/// Builds the log filter.
///
/// If debug is off, the log level is `RUST_LOG`.
/// Otherwise, the log level is at least as verbose as `debug`, or `RUST_LOG` if that would make it more verbose.
///
/// # Arguments
///
/// - `debug` (`bool`) - Whether the bot is being run in debug mode.
///
/// # Returns
///
/// - `EnvFilter` - The log filter.
fn build_filter(debug: bool) -> EnvFilter {
    let rust_log = env::var("RUST_LOG").unwrap_or_default();
    let filter = EnvFilter::builder()
        .with_default_directive(LevelFilter::INFO.into())
        .parse_lossy(&rust_log);

    if !debug {
        return filter;
    };

    // the global level is a bare directive like "trace" (no `target=`)
    // if there are several, the last one wins
    let global = rust_log
        .split(",")
        .filter_map(|d| d.trim().parse::<LevelFilter>().ok())
        .last();

    // in tracing, more verbose levels compare greater: TRACE > DEBUG > INFO
    if global.is_none_or(|lvl| lvl < LevelFilter::DEBUG) {
        filter.add_directive(LevelFilter::DEBUG.into())
    } else {
        filter
    }
}

/// Configures logging options.
///
/// # Arguments
///
/// - `debug` (`bool`) - Whether the bot is being run in debug mode.
/// - `log_file` (`Option<&str>`) - The file to write logs to, if any.
///
/// # Panics
///
/// Panics if the log file cannot be opened.
pub fn config_logging(debug_on: bool, log_file: Option<String>) {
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
        .with(build_filter(debug_on))
        .with(layers)
        .init();
    info!("Logging config: debug={debug_on}, log_file={log_file:?}");
}
