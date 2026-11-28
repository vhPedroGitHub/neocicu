//! Neocicu desktop app entry point.
//!
//! Application shell (task T-101): eframe/egui + wgpu window with a menu bar,
//! toolbar, adjustable + persistent dockable panels, light/dark theming, HiDPI
//! scaling and keyboard accessibility. This is the app shell only — not a
//! circuit editor.

mod app;
mod dock;

fn main() -> eframe::Result {
    app::run()
}
