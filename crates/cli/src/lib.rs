//! Local diagnostics for the CLI boundary; no user data is collected here.

use tracing::Level;
use tracing_subscriber::filter::LevelFilter;

/// Install a fixed panic message, deliberately omitting payload and location.
///
/// This does not catch a panic or change the process's failure behavior.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|_| {
        eprintln!("neocicu-cli: unexpected internal failure");
    }));
}

/// Configure optional local, structured stderr logging.
///
/// `None` disables events. Call once, before emitting events.
pub fn init_logging(
    level: Option<Level>,
) -> Result<(), tracing::subscriber::SetGlobalDefaultError> {
    let filter = level.map_or(LevelFilter::OFF, LevelFilter::from_level);
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(filter)
        .with_writer(std::io::stderr)
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .finish();
    tracing::subscriber::set_global_default(subscriber)
}
