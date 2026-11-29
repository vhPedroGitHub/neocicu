//! Neocicu desktop app entry point.
//!
//! Application shell (task T-101): eframe/egui + wgpu window with a menu bar,
//! toolbar, adjustable + persistent dockable panels, light/dark theming, HiDPI
//! scaling and keyboard accessibility. This is the app shell only — not a
//! circuit editor.

mod app;
mod dock;
mod organizer;
mod schematic_canvas;

fn main() -> std::process::ExitCode {
    neocicu_observability::install_panic_hook("neocicu");
    let level = neocicu_observability::verbosity(std::env::args_os().skip(1));
    if neocicu_observability::init_logging(level).is_err() {
        eprintln!("neocicu: unable to initialize local logging");
        return std::process::ExitCode::FAILURE;
    }
    neocicu_observability::lifecycle(tracing::Level::INFO, "app.start", "Application started");
    neocicu_observability::lifecycle(
        tracing::Level::DEBUG,
        "app.shell",
        "Application shell selected",
    );
    neocicu_observability::lifecycle(
        tracing::Level::TRACE,
        "app.ready",
        "Application entrypoint ready",
    );
    if app::run().is_err() {
        eprintln!("neocicu: unable to run application");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
