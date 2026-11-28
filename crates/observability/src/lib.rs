//! Local diagnostics for application entrypoints.
//!
//! Only explicitly targeted, fixed lifecycle events are accepted. Call sites
//! must never attach user data or other sensitive fields.

use std::ffi::OsString;
use tracing::Level;
use tracing_subscriber::filter::{filter_fn, LevelFilter};
use tracing_subscriber::prelude::*;

/// Parse the CLI-compatible verbosity flags without interpreting arguments after `--`.
pub fn verbosity(args: impl IntoIterator<Item = OsString>) -> LevelFilter {
    let mut count = 0_u8;
    for arg in args {
        if arg == "--" {
            break;
        }
        if arg == "--verbose" {
            count = count.saturating_add(1);
        }
    }
    match count {
        0 => LevelFilter::OFF,
        1 => LevelFilter::DEBUG,
        _ => LevelFilter::TRACE,
    }
}

/// Install a generic panic message without payload, location, or backtrace.
pub fn install_panic_hook(program: &'static str) {
    std::panic::set_hook(Box::new(move |_| {
        eprintln!("{program}: unexpected internal failure");
    }));
}

/// Install the local stderr subscriber, excluding third-party events.
pub fn init_logging(level: LevelFilter) -> Result<(), tracing::subscriber::SetGlobalDefaultError> {
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .with_filter(filter_fn(move |metadata| {
            metadata.target() == "neocicu.diagnostics" && *metadata.level() <= level
        }));
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer))
}

/// Emit an entrypoint lifecycle event using only a fixed name and message.
pub fn lifecycle(level: Level, event: &'static str, message: &'static str) {
    match level {
        Level::ERROR => tracing::error!(target: "neocicu.diagnostics", event, "{message}"),
        Level::WARN => tracing::warn!(target: "neocicu.diagnostics", event, "{message}"),
        Level::INFO => tracing::info!(target: "neocicu.diagnostics", event, "{message}"),
        Level::DEBUG => tracing::debug!(target: "neocicu.diagnostics", event, "{message}"),
        Level::TRACE => tracing::trace!(target: "neocicu.diagnostics", event, "{message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbosity_stops_at_separator() {
        for (args, expected) in [
            (vec![], LevelFilter::OFF),
            (vec!["--verbose"], LevelFilter::DEBUG),
            (vec!["--verbose", "--verbose"], LevelFilter::TRACE),
            (vec!["--", "--verbose"], LevelFilter::OFF),
        ] {
            assert_eq!(verbosity(args.into_iter().map(OsString::from)), expected);
        }
    }
}
