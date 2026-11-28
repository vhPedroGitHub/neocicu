//! Headless CLI scaffold. Real subcommands are planned in task T-402.

use tracing::Level;

fn main() {
    // Install before argument handling: panic payloads and locations may contain
    // private user input, so the default hook must never print them.
    neocicu_cli::install_panic_hook();
    let mut verbosity = 0_u8;
    for arg in std::env::args_os().skip(1) {
        if arg == "--" {
            break;
        }
        if arg == "--verbose" {
            verbosity = verbosity.saturating_add(1);
        }
    }
    let level = match verbosity {
        0 => None,
        1 => Some(Level::DEBUG),
        _ => Some(Level::TRACE),
    };
    if neocicu_cli::init_logging(level).is_err() {
        eprintln!("neocicu-cli: unable to initialize local logging");
        std::process::exit(1);
    }
    tracing::info!(event = "cli.start", "CLI started");
    tracing::debug!(event = "cli.scaffold", "CLI scaffold selected");
    tracing::trace!(event = "cli.ready", "CLI ready");
    println!("neocicu-cli scaffold");
    println!("implemented in task T-402. See docs/ and tasks/.");
}
