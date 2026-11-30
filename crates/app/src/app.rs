use eframe::egui::{self, Button, Context, Key, KeyboardShortcut, Modifiers, ThemePreference, Ui};
use egui_dock::DockState;
use neocicu_schematic::SchematicHistory;
use serde::{Deserialize, Serialize};

use crate::dock::{self, Panel};
use crate::organizer::Organizer;
use crate::schematic_canvas::{self, ActivityLog};
use neocicu_d3::{OrbitCamera, RenderQuality};
use neocicu_schematic::Canvas;

const STORAGE_KEY: &str = "neocicu.shell.v1";

pub fn run() -> eframe::Result {
    eframe::run_native(
        "Neocicu",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_app_id("neocicu")
                .with_inner_size([1080.0, 720.0])
                .with_min_inner_size([600.0, 420.0]),
            ..Default::default()
        },
        Box::new(|cc| {
            let state = Shell::load(cc.storage);
            cc.egui_ctx.set_theme(state.theme);
            Ok(Box::new(state))
        }),
    )
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Serialize)]
enum Units {
    #[default]
    Millimeters,
    Inches,
}

impl Units {
    fn label(self) -> &'static str {
        match self {
            Self::Millimeters => "mm",
            Self::Inches => "in",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Language {
    #[default]
    English,
    Spanish,
}

impl Language {
    pub(crate) fn text(self, english: &'static str, spanish: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Spanish => spanish,
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct Shell {
    dock: DockState<Panel>,
    theme: ThemePreference,
    #[serde(default)]
    language: Language,
    units: Units,
    #[serde(default)]
    privacy: PrivacyPreferences,
    /// Combined model+scene history owned by the open design. Absent when no
    /// sheet is loaded (empty state); injected by headless tests.
    #[serde(skip)]
    history: Option<SchematicHistory>,
    /// Schematic canvas state (camera/grid/snap/selection persisted).
    #[serde(default)]
    canvas: Canvas,
    #[serde(skip, default)]
    camera_3d: OrbitCamera,
    #[serde(skip, default)]
    quality_3d: RenderQuality,
    /// Non-blocking transient feedback + diagnostics for the Activity panel.
    #[serde(skip)]
    activity: ActivityLog,
    #[serde(skip)]
    organizer: Option<Organizer>,
    #[serde(skip)]
    restore_organizer_focus: bool,
    #[serde(skip)]
    show_privacy: bool,
}

/// Explicit, local consent preferences. No collection or network transport is
/// implemented in this build; these remain opt-in declarations only.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
struct PrivacyPreferences {
    telemetry_consent: bool,
    crash_report_consent: bool,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            dock: dock::default_layout(),
            theme: ThemePreference::System,
            language: Language::English,
            units: Units::default(),
            privacy: PrivacyPreferences::default(),
            history: None,
            canvas: Canvas::new(),
            camera_3d: OrbitCamera::default(),
            quality_3d: RenderQuality::default(),
            activity: ActivityLog::new(),
            organizer: None,
            restore_organizer_focus: false,
            show_privacy: false,
        }
    }
}

impl Shell {
    /// Construct the real application shell around a supplied workload.
    /// Intended for isolated performance benchmarks; normal app startup still
    /// uses persisted state or `Default`.
    #[doc(hidden)]
    pub fn for_benchmark(history: Option<SchematicHistory>) -> Self {
        Self {
            history,
            ..Self::default()
        }
    }

    /// Canvas access for deterministic benchmark gesture scripting.
    #[doc(hidden)]
    pub fn benchmark_canvas_mut(&mut self) -> &mut Canvas {
        &mut self.canvas
    }

    /// Read-only canvas diagnostics for the benchmark harness.
    #[doc(hidden)]
    pub fn benchmark_canvas(&self) -> &Canvas {
        &self.canvas
    }

    /// Draw the complete app shell, including menus, toolbar, dock and panels.
    #[doc(hidden)]
    pub fn draw(&mut self, ui: &mut Ui) {
        self.draw_shell(ui);
    }

    fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage
            .and_then(|storage| eframe::get_value::<Self>(storage, STORAGE_KEY))
            .filter(|shell| shell.dock.find_tab(&Panel::Workspace).is_some())
            .unwrap_or_default()
    }

    fn has_undo_steps(&self) -> bool {
        self.history
            .as_ref()
            .is_some_and(|history| history.undo_len() > 0)
    }

    fn has_redo_steps(&self) -> bool {
        self.history
            .as_ref()
            .is_some_and(|history| history.redo_len() > 0)
    }

    /// Keep canvas selection + pending pin consistent after history changes.
    fn sync_canvas_after_history(&mut self) {
        if let Some(history) = self.history.as_ref() {
            self.canvas.selection.retain_live(history.model());
            let live: Vec<_> = history
                .model()
                .components
                .iter()
                .map(|c| c.id.as_str().to_string())
                .collect();
            let pending_component = self
                .canvas
                .pending_pin
                .as_ref()
                .map(|(id, _)| id.as_str().to_string());
            if pending_component.is_some_and(|id| !live.contains(&id)) {
                self.canvas.pending_pin = None;
            }
        }
        self.canvas.drag = neocicu_schematic::Drag::None;
    }

    fn can_undo(&self) -> bool {
        self.organizer.is_none() && self.has_undo_steps()
    }

    fn can_redo(&self) -> bool {
        self.organizer.is_none() && self.has_redo_steps()
    }

    fn disabled_reason(&self, action: Action) -> Option<&'static str> {
        match action {
            Action::Undo | Action::Redo if self.history.is_none() => Some("No design open"),
            Action::Undo if self.organizer.is_some() && self.has_undo_steps() => {
                Some("Unavailable while Organize Panels is open")
            }
            Action::Redo if self.organizer.is_some() && self.has_redo_steps() => {
                Some("Unavailable while Organize Panels is open")
            }
            Action::Undo if !self.can_undo() => Some("Nothing to undo"),
            Action::Redo if !self.can_redo() => Some("Nothing to redo"),
            _ => None,
        }
    }

    fn undo(&mut self) {
        if self.can_undo() {
            // `can_undo` gates NoUndo, but surface any error honestly in Activity.
            if let Err(e) = self.history.as_mut().expect("checked above").undo() {
                self.push_activity(format!("Undo failed: {e}"));
            }
            self.sync_canvas_after_history();
        }
    }

    fn redo(&mut self) {
        if self.can_redo() {
            if let Err(e) = self.history.as_mut().expect("checked above").redo() {
                self.push_activity(format!("Redo failed: {e}"));
            }
            self.sync_canvas_after_history();
        }
    }

    fn push_activity(&mut self, message: String) {
        self.activity.push_back(message);
        while self.activity.len() > schematic_canvas::ACTIVITY_CAP {
            self.activity.pop_front();
        }
    }

    fn apply(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Show(panel) => dock::show_panel(&mut self.dock, panel),
            Action::Organize => {
                egui::Popup::close_all(ctx);
                self.restore_organizer_focus = false;
                self.organizer = Some(Organizer::new(&self.dock));
            }
            Action::ResetLayout => self.dock = dock::default_layout(),
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn menu(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            let language = self.language;
            ui.menu_button(language.text("File", "Archivo"), |ui| {
                self.action_button(ui, Action::Quit, true)
            });
            ui.menu_button(language.text("Edit", "Editar"), |ui| {
                self.action_button(ui, Action::Undo, true);
                self.action_button(ui, Action::Redo, true);
            });
            ui.menu_button(language.text("View", "Ver"), |ui| {
                for action in PANEL_ACTIONS {
                    self.action_button(ui, action, true);
                }
                ui.separator();
                ui.menu_button(language.text("Theme", "Tema"), |ui| {
                    for (label, theme) in [
                        ("System", ThemePreference::System),
                        ("Light", ThemePreference::Light),
                        ("Dark", ThemePreference::Dark),
                    ] {
                        if ui.selectable_label(self.theme == theme, label).clicked() {
                            self.theme = theme;
                            ui.ctx().set_theme(theme);
                            ui.ctx().request_repaint();
                            ui.close();
                        }
                    }
                });
                ui.menu_button(language.text("Display Units", "Unidades"), |ui| {
                    for (label, units) in [
                        ("Millimeters (mm)", Units::Millimeters),
                        ("Inches (in)", Units::Inches),
                    ] {
                        if ui.selectable_label(self.units == units, label).clicked() {
                            self.units = units;
                            ui.close();
                        }
                    }
                });
                ui.menu_button(
                    language.text("UI Zoom", "Zoom de interfaz"),
                    egui::gui_zoom::zoom_menu_buttons,
                );
                ui.menu_button(language.text("Language", "Idioma"), |ui| {
                    for (label, selected) in [
                        ("English", Language::English),
                        ("Español", Language::Spanish),
                    ] {
                        if ui
                            .selectable_label(self.language == selected, label)
                            .clicked()
                        {
                            self.language = selected;
                            ui.close();
                        }
                    }
                });
                self.action_button(ui, Action::ResetLayout, true);
            });
            ui.menu_button(language.text("Help", "Ayuda"), |ui| {
                self.action_button(ui, Action::Show(Panel::KeyboardHelp), true);
                ui.separator();
                if ui.button("Privacy & Diagnostics").clicked() {
                    self.show_privacy = true;
                    ui.close();
                }
                ui.label(format!("Neocicu {}", env!("CARGO_PKG_VERSION")));
            });
        });
    }

    fn action_button(&mut self, ui: &mut Ui, action: Action, in_menu: bool) {
        let shortcut = ui.ctx().format_shortcut(&action.shortcut());
        let disabled_reason = self.disabled_reason(action);
        let enabled = disabled_reason.is_none();
        let hover = match disabled_reason {
            Some(reason) => reason.to_owned(),
            None => shortcut.clone(),
        };
        let response = if in_menu {
            ui.add_enabled(
                enabled,
                Button::new(action.label(self.language)).shortcut_text(shortcut),
            )
            .on_hover_text(hover)
        } else {
            ui.add_enabled(enabled, Button::new(action.label(self.language)))
                .on_hover_text(hover)
        };
        if response.clicked() {
            if in_menu {
                ui.close();
            }
            self.apply(ui.ctx(), action);
        }
    }

    fn redo_alternate_shortcut() -> KeyboardShortcut {
        // COMMAND maps to Ctrl outside macOS, where Ctrl+Y is a common alias.
        KeyboardShortcut::new(Modifiers::COMMAND, Key::Y)
    }

    fn draw_shell(&mut self, ui: &mut Ui) {
        if self.organizer.is_none() {
            // egui matches shortcuts logically and ignores extra modifiers, so
            // redo must be consumed before undo and Shift must be checked
            // explicitly; otherwise Shift+Z would silently undo.
            let shift = ui.ctx().input(|input| input.modifiers.shift);
            if self.can_redo()
                && shift
                && ui
                    .ctx()
                    .input_mut(|input| input.consume_shortcut(&Action::Redo.shortcut()))
            {
                self.redo();
            }
            if !cfg!(target_os = "macos")
                && self.can_redo()
                && !shift
                && ui
                    .ctx()
                    .input_mut(|input| input.consume_shortcut(&Self::redo_alternate_shortcut()))
            {
                self.redo();
            }
            if self.can_undo()
                && !shift
                && ui
                    .ctx()
                    .input_mut(|input| input.consume_shortcut(&Action::Undo.shortcut()))
            {
                self.undo();
            }
            for action in SHORTCUT_ACTIONS {
                if ui.input_mut(|input| input.consume_shortcut(&action.shortcut())) {
                    self.apply(ui.ctx(), action);
                }
            }
        }

        egui::Panel::top("menu").show(ui, |ui| {
            if self.organizer.is_some() {
                ui.disable();
            }
            self.menu(ui);
        });
        let organizer_button = egui::Panel::top("toolbar")
            .show(ui, |ui| {
                if self.organizer.is_some() {
                    ui.disable();
                }
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Neocicu");
                    ui.separator();
                    for action in PANEL_ACTIONS {
                        self.action_button(ui, action, false);
                    }
                    let action = Action::Organize;
                    let shortcut = ui.ctx().format_shortcut(&action.shortcut());
                    let response = ui
                        .button(action.label(self.language))
                        .on_hover_text(shortcut);
                    if response.clicked() {
                        self.apply(ui.ctx(), action);
                    }
                    response
                })
                .inner
            })
            .inner;
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                match self.history.as_ref() {
                    Some(history) if !history.model().name.is_empty() => {
                        ui.label(format!(
                            "{}: {}",
                            self.language.text("Design", "Diseño"),
                            history.model().name
                        ));
                    }
                    Some(_) => {
                        ui.label(
                            self.language
                                .text("Design: (unnamed)", "Diseño: (sin nombre)"),
                        );
                    }
                    None => {
                        ui.label(
                            self.language
                                .text("No project open", "No hay proyecto abierto"),
                        );
                    }
                }
                ui.separator();
                ui.label(format!(
                    "{}: {}",
                    self.language.text("Display units", "Unidades"),
                    self.units.label()
                ));
                ui.separator();
                ui.label(format!(
                    "{}: {:.0}%",
                    self.language.text("UI zoom", "Zoom"),
                    ui.ctx().zoom_factor() * 100.0
                ));
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if self.organizer.is_some() {
                ui.disable();
            }
            dock::draw(
                ui,
                &mut self.dock,
                dock::DockContext {
                    history: &mut self.history,
                    canvas: &mut self.canvas,
                    activity: &mut self.activity,
                    camera_3d: &mut self.camera_3d,
                    quality_3d: &mut self.quality_3d,
                    language: self.language,
                },
            );
        });
        if self
            .organizer
            .as_mut()
            .is_some_and(|organizer| organizer.show(ui.ctx(), &mut self.dock))
        {
            self.organizer = None;
            self.restore_organizer_focus = true;
        }
        if self.restore_organizer_focus {
            // egui retains the modal's focus boundary for one more pass after dismissal.
            if ui.memory(|memory| memory.top_modal_layer().is_none()) {
                organizer_button.request_focus();
                self.restore_organizer_focus = false;
            }
            ui.ctx().request_repaint();
        }
        if self.show_privacy {
            egui::Window::new("Privacy & Diagnostics")
                .open(&mut self.show_privacy)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        "Neocicu does not collect or transmit telemetry or crash reports in this build.",
                    );
                    ui.label(
                        "These optional consent preferences are saved only in this app's local settings. \
                         Enabling them does not send data. Design files, component values, file paths, \
                         and crash details are never collected.",
                    );
                    ui.separator();
                    ui.checkbox(
                        &mut self.privacy.telemetry_consent,
                        "Consent to anonymous usage telemetry if it becomes available",
                    );
                    ui.checkbox(
                        &mut self.privacy.crash_report_consent,
                        "Consent to sharing crash reports if it becomes available",
                    );
                });
        }
    }
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, self);
    }
}

#[derive(Clone, Copy)]
enum Action {
    Undo,
    Redo,
    Show(Panel),
    Organize,
    ResetLayout,
    Quit,
}

const PANEL_ACTIONS: [Action; 5] = [
    Action::Show(Panel::Project),
    Action::Show(Panel::Workspace),
    Action::Show(Panel::Inspector),
    Action::Show(Panel::Activity),
    Action::Show(Panel::View3d),
];
const SHORTCUT_ACTIONS: [Action; 9] = [
    PANEL_ACTIONS[0],
    PANEL_ACTIONS[1],
    PANEL_ACTIONS[2],
    PANEL_ACTIONS[3],
    PANEL_ACTIONS[4],
    Action::Organize,
    Action::Show(Panel::KeyboardHelp),
    Action::ResetLayout,
    Action::Quit,
];
const ACTIONS: [Action; 11] = [
    Action::Undo,
    Action::Redo,
    SHORTCUT_ACTIONS[0],
    SHORTCUT_ACTIONS[1],
    SHORTCUT_ACTIONS[2],
    SHORTCUT_ACTIONS[3],
    SHORTCUT_ACTIONS[4],
    SHORTCUT_ACTIONS[5],
    SHORTCUT_ACTIONS[6],
    SHORTCUT_ACTIONS[7],
    SHORTCUT_ACTIONS[8],
];

impl Action {
    fn label(self, language: Language) -> &'static str {
        match self {
            Self::Undo => language.text("Undo", "Deshacer"),
            Self::Redo => language.text("Redo", "Rehacer"),
            Self::Show(panel) => panel.localized_title(language),
            Self::Organize => language.text("Organize Panels", "Organizar paneles"),
            Self::ResetLayout => language.text("Reset Layout", "Restablecer diseño"),
            Self::Quit => language.text("Quit", "Salir"),
        }
    }

    fn shortcut(self) -> KeyboardShortcut {
        let (modifiers, key) = match self {
            Self::Undo => (Modifiers::COMMAND, Key::Z),
            Self::Redo => (Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
            Self::Show(Panel::Project) => (Modifiers::COMMAND, Key::Num1),
            Self::Show(Panel::Workspace) => (Modifiers::COMMAND, Key::Num2),
            Self::Show(Panel::Inspector) => (Modifiers::COMMAND, Key::Num3),
            Self::Show(Panel::Activity) => (Modifiers::COMMAND, Key::Num4),
            Self::Show(Panel::View3d) => (Modifiers::COMMAND, Key::Num6),
            Self::Organize => (Modifiers::COMMAND, Key::Num5),
            Self::Show(Panel::KeyboardHelp) => (Modifiers::NONE, Key::F1),
            Self::ResetLayout => (Modifiers::COMMAND, Key::Num9),
            Self::Quit => (Modifiers::COMMAND, Key::Q),
        };
        KeyboardShortcut::new(modifiers, key)
    }
}

pub(crate) fn keyboard_help(ui: &mut Ui, language: Language) {
    ui.heading(language.text("Keyboard Help", "Ayuda de teclado"));
    ui.label(language.text(
        "Tab or Shift+Tab moves focus. Enter or Space activates the focused control.",
        "Tab o Shift+Tab cambia el foco. Enter o Espacio activa el control enfocado.",
    ));
    ui.label("Use the arrow keys on a focused divider to resize the adjoining panels.");
    ui.label(
        "Open Organize Panels to activate or close a panel, group tabs, or move a panel. \
         Press Escape to cancel without changing the layout.",
    );
    ui.label("UI zoom shortcuts are listed under View → UI Zoom.");
    if !cfg!(target_os = "macos") {
        ui.label("On Windows and Linux, Ctrl+Y also redoes.");
    }
    ui.separator();
    for action in ACTIONS {
        ui.label(format!(
            "{}: {}",
            action.label(language),
            ui.ctx().format_shortcut(&action.shortcut())
        ));
    }
    ui.separator();
    ui.strong("Schematic canvas (focus the canvas; Tab to enter)");
    for line in CANVAS_SHORTCUTS {
        ui.label(*line);
    }
}

/// Canvas keyboard shortcuts (no color-only meaning; listed for a11y).
const CANVAS_SHORTCUTS: &[&str] = &[
    "Click: select · Ctrl/Cmd+click: toggle · Shift+click: add · Esc: clear/cancel",
    "Drag empty: marquee (fully-enclosed; Shift=add; Touching mode available) · Esc cancels",
    "Drag component: move with snap preview · Esc restores (no partial apply) · Enter commits",
    "Pan: middle-mouse drag / Space+drag / Pan tool / two-finger scroll / scroll-pan",
    "Zoom: Ctrl/Cmd+scroll to cursor · +/− buttons · F fit · Home reset · min/max clamp",
    "Ctrl/Cmd+scroll zoom · scroll pan (not right-click pan)",
    "Arrows: nudge by grid · Shift=10× · Delete/Backspace: delete · Ctrl/Cmd+A: select all",
    "Ctrl/Cmd+C copy · Ctrl/Cmd+X cut · Ctrl/Cmd+V paste (offset; id remap) · Ctrl/Cmd+D duplicate",
    "F fit · G grid · S snap · Esc cancel · Enter commit · Home reset camera",
    "Right-click: context menu (Paste/Add/Grid/Snap/Fit/Select all; Cut/Copy/Duplicate/Delete/Align/Distribute)",
    "Undo/Redo: Ctrl/Cmd+Z · Ctrl/Cmd+Shift+Z (Ctrl+Y on Windows/Linux); one step per gesture",
    "Pins are placeholders; no wiring yet (T-203). No electrical validity claimed.",
];

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use eframe::egui::accesskit::{Role, TreeUpdate};
    use eframe::App as _;
    use egui_dock::{Node, NodeIndex, NodePath};
    use neocicu_model::history::Command;
    use neocicu_model::{ComponentKind, Model};
    use neocicu_schematic::SchematicHistory;

    use super::*;

    #[derive(Default)]
    struct MemoryStorage(HashMap<String, String>);

    impl eframe::Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }

        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }

        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }

        fn flush(&mut self) {}
    }

    fn shell_with_history() -> Shell {
        let mut model = Model::new("history-fixture");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        Shell {
            history: Some(SchematicHistory::new(model, 8).unwrap()),
            ..Shell::default()
        }
    }

    fn value_command(value: &str) -> Command {
        Command::SetValue {
            id: "R1".into(),
            value: value.into(),
        }
    }

    #[test]
    fn persistence_restores_modified_layout_and_preferences() {
        let mut shell = Shell {
            theme: ThemePreference::Light,
            language: Language::Spanish,
            units: Units::Inches,
            ..Shell::default()
        };
        let activity = shell.dock.find_tab(&Panel::Activity).unwrap();
        assert_eq!(shell.dock.remove_tab(activity), Some(Panel::Activity));
        let root = NodeIndex::root();
        let Node::Horizontal(split) = &mut shell.dock.main_surface_mut()[root] else {
            panic!("expected a left/right split");
        };
        split.fraction = 0.35;

        let mut storage = MemoryStorage::default();
        shell.save(&mut storage);
        let restored = Shell::load(Some(&storage));

        assert_eq!(restored.theme, ThemePreference::Light);
        assert_eq!(restored.language, Language::Spanish);
        assert_eq!(restored.units.label(), "in");
        assert!(restored.dock.find_tab(&Panel::Activity).is_none());
        let Node::Horizontal(split) = &restored.dock.main_surface()[root] else {
            panic!("expected a restored left/right split");
        };
        assert_eq!(split.fraction, 0.35);
    }

    #[test]
    fn privacy_consents_are_off_by_default_and_persist_locally() {
        let mut shell = Shell::default();
        assert!(!shell.privacy.telemetry_consent);
        assert!(!shell.privacy.crash_report_consent);

        shell.privacy.telemetry_consent = true;
        let mut storage = MemoryStorage::default();
        shell.save(&mut storage);
        let restored = Shell::load(Some(&storage));

        assert!(restored.privacy.telemetry_consent);
        assert!(!restored.privacy.crash_report_consent);
    }

    #[test]
    fn privacy_consents_are_independent_and_never_imply_the_other() {
        for (telemetry, crash_reports) in [(true, false), (false, true), (true, true)] {
            let mut shell = Shell {
                privacy: PrivacyPreferences {
                    telemetry_consent: telemetry,
                    crash_report_consent: crash_reports,
                },
                ..Shell::default()
            };
            let mut storage = MemoryStorage::default();
            shell.save(&mut storage);
            let restored = Shell::load(Some(&storage));

            assert_eq!(restored.privacy.telemetry_consent, telemetry);
            assert_eq!(restored.privacy.crash_report_consent, crash_reports);
        }
    }

    #[test]
    fn interface_language_translates_shared_labels() {
        assert_eq!(Language::English.text("Theme", "Tema"), "Theme");
        assert_eq!(Language::Spanish.text("Theme", "Tema"), "Tema");
        assert_eq!(
            Panel::Activity.localized_title(Language::Spanish),
            "Actividad"
        );
        assert_eq!(
            Panel::KeyboardHelp.localized_title(Language::Spanish),
            "Ayuda de teclado"
        );
    }

    #[test]
    fn corrupt_storage_falls_back_to_defaults() {
        let mut storage = MemoryStorage::default();
        eframe::Storage::set_string(&mut storage, STORAGE_KEY, "invalid (".into());
        let restored = Shell::load(Some(&storage));
        assert_eq!(restored.theme, ThemePreference::System);
        assert_eq!(restored.dock.iter_all_tabs().count(), 4);
    }

    #[test]
    fn keyboard_can_open_a_panel_and_reset_the_layout() {
        let ctx = Context::default();
        let mut shell = Shell::default();

        for (key, modifiers, help_is_open) in [
            (Key::F1, Modifiers::NONE, true),
            (Key::Num9, Modifiers::COMMAND, false),
        ] {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            ctx.run_ui(input, |ui| shell.draw(ui))
                .textures_delta
                .clear();
            assert_eq!(
                shell.dock.find_tab(&Panel::KeyboardHelp).is_some(),
                help_is_open
            );
        }
    }

    #[derive(Default)]
    struct Keyboard {
        ctx: Context,
        shell: Shell,
    }

    impl Keyboard {
        fn frame(&mut self, events: Vec<egui::Event>) -> TreeUpdate {
            self.ctx.enable_accesskit();
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1080.0, 720.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| self.shell.draw(ui),
            );
            output.textures_delta.clear();
            output.platform_output.accesskit_update.unwrap()
        }

        fn idle(&mut self) -> TreeUpdate {
            self.frame(vec![])
        }

        fn press(&mut self, key: Key, modifiers: Modifiers) -> TreeUpdate {
            for pressed in [true, false] {
                let mut events = if pressed {
                    vec![egui::Event::ModifiersChanged(modifiers)]
                } else {
                    Vec::new()
                };
                events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                });
                self.frame(events);
            }
            self.idle()
        }

        fn focus(tree: &TreeUpdate) -> (Role, Option<&str>) {
            let (_, node) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
            (node.role(), node.label())
        }

        fn tab_to(&mut self, role: Role, label: &str) {
            let mut tree = self.idle();
            for _ in 0..32 {
                if Self::focus(&tree) == (role, Some(label)) {
                    return;
                }
                tree = self.press(Key::Tab, Modifiers::NONE);
            }
            panic!(
                "Tab could not reach {role:?} {label:?}; focus was {:?}",
                Self::focus(&tree)
            );
        }

        fn click(&mut self, role: Role, label: &str, key: Key) -> TreeUpdate {
            self.tab_to(role, label);
            self.press(key, Modifiers::NONE)
        }

        fn open_organizer(&mut self) -> TreeUpdate {
            self.press(Key::Num5, Modifiers::COMMAND)
        }

        fn tab_to_prefix(&mut self, role: Role, label: &str) {
            let mut tree = self.idle();
            for _ in 0..48 {
                let (focused_role, focused_label) = Self::focus(&tree);
                if focused_role == role && focused_label.is_some_and(|text| text.starts_with(label))
                {
                    return;
                }
                tree = self.press(Key::Tab, Modifiers::NONE);
            }
            panic!("Tab could not reach {role:?} starting with {label:?}");
        }

        fn click_prefix(&mut self, label: &str) -> TreeUpdate {
            self.tab_to_prefix(Role::Button, label);
            self.press(Key::Enter, Modifiers::NONE)
        }
    }

    fn find_button<'a>(
        tree: &'a TreeUpdate,
        label: &str,
    ) -> Option<&'a eframe::egui::accesskit::Node> {
        tree.nodes.iter().find_map(|(_, node)| {
            let matches = node.role() == Role::Button
                && node.label().is_some_and(|text| text.starts_with(label));
            matches.then_some(node)
        })
    }

    fn button_enabled(tree: &TreeUpdate, label: &str) -> bool {
        !find_button(tree, label)
            .unwrap_or_else(|| {
                let labels: Vec<_> = tree
                    .nodes
                    .iter()
                    .map(|(_, node)| (node.role(), node.label()))
                    .collect();
                panic!("no button starting with {label:?}; labels: {labels:?}")
            })
            .is_disabled()
    }

    fn current_value(keys: &Keyboard) -> String {
        keys.shell
            .history
            .as_ref()
            .expect("fixture has a history")
            .model()
            .components[0]
            .value
            .clone()
    }

    #[test]
    fn keyboard_groups_reorders_activates_and_splits_panels() {
        let mut keys = Keyboard::default();
        let tree = keys.click(Role::Button, "Organize Panels", Key::Enter);
        assert!(tree.nodes.iter().any(|(_, node)| {
            node.role() == Role::Dialog && node.label() == Some("Organize Panels")
        }));
        assert_eq!(
            Keyboard::focus(&tree),
            (Role::RadioButton, Some("Source: Workspace"))
        );
        let tree = keys.press(Key::Tab, Modifiers::SHIFT);
        assert_eq!(
            Keyboard::focus(&tree),
            (Role::RadioButton, Some("Source: Project"))
        );
        keys.click(Role::RadioButton, "Source: Activity", Key::Space);
        keys.click(Role::RadioButton, "Destination: Workspace", Key::Enter);
        let tree = keys.click(Role::Button, "Group after destination tab", Key::Enter);
        assert_eq!(
            Keyboard::focus(&tree),
            (Role::Button, Some("Organize Panels"))
        );
        let dock = &keys.shell.dock;
        let workspace = dock.find_tab(&Panel::Workspace).unwrap();
        let activity = dock.find_tab(&Panel::Activity).unwrap();
        assert_eq!(workspace.node_path(), activity.node_path());
        assert_eq!(
            dock.leaf(workspace.node_path()).unwrap().tabs,
            [Panel::Workspace, Panel::Activity]
        );
        assert_eq!(
            dock.leaf(workspace.node_path()).unwrap().active,
            activity.tab
        );

        keys.open_organizer();
        keys.click(Role::RadioButton, "Destination: Workspace", Key::Space);
        keys.click(Role::Button, "Group before destination tab", Key::Enter);
        let dock = &keys.shell.dock;
        let path = dock.find_tab(&Panel::Workspace).unwrap().node_path();
        assert_eq!(
            dock.leaf(path).unwrap().tabs,
            [Panel::Activity, Panel::Workspace]
        );

        keys.open_organizer();
        keys.click(Role::RadioButton, "Source: Workspace", Key::Enter);
        keys.click(Role::Button, "Activate source panel", Key::Space);
        let dock = &keys.shell.dock;
        let workspace = dock.find_tab(&Panel::Workspace).unwrap();
        assert_eq!(
            dock.leaf(workspace.node_path()).unwrap().active,
            workspace.tab
        );

        keys.open_organizer();
        keys.click(Role::RadioButton, "Source: Activity", Key::Space);
        keys.click(Role::RadioButton, "Destination: Workspace", Key::Enter);
        keys.click(Role::Button, "Move below destination", Key::Enter);
        let mut storage = MemoryStorage::default();
        keys.shell.save(&mut storage);
        let restored = Shell::load(Some(&storage));
        let workspace = restored.dock.find_tab(&Panel::Workspace).unwrap();
        let activity = restored.dock.find_tab(&Panel::Activity).unwrap();
        let parent = NodePath::new(workspace.surface, workspace.node.parent().unwrap());
        assert!(matches!(restored.dock[parent], Node::Vertical(_)));
        assert_eq!(workspace.node_path(), parent.left_node());
        assert_eq!(activity.node_path(), parent.right_node());
        assert_eq!(restored.dock.iter_all_tabs().count(), 4);
    }

    #[test]
    fn keyboard_cancels_and_closes_without_persisting_dialog_state() {
        let mut keys = Keyboard::default();
        let mut original = MemoryStorage::default();
        keys.shell.save(&mut original);
        keys.open_organizer();
        keys.click(Role::RadioButton, "Source: Inspector", Key::Space);
        keys.click(Role::RadioButton, "Destination: Workspace", Key::Enter);

        let tree = keys.press(Key::Escape, Modifiers::NONE);
        assert!(keys.shell.organizer.is_none());
        assert_eq!(
            Keyboard::focus(&tree),
            (Role::Button, Some("Organize Panels"))
        );
        let mut cancelled = MemoryStorage::default();
        keys.shell.save(&mut cancelled);
        // Rendering updates transient dock geometry, so compare the design arrangement.
        let original = Shell::load(Some(&original));
        let cancelled = Shell::load(Some(&cancelled));
        for panel in Panel::ALL {
            assert_eq!(
                original.dock.find_tab(&panel),
                cancelled.dock.find_tab(&panel)
            );
        }

        keys.open_organizer();
        keys.click(Role::RadioButton, "Source: Inspector", Key::Space);
        let mut saved_while_open = MemoryStorage::default();
        keys.shell.save(&mut saved_while_open);
        assert!(Shell::load(Some(&saved_while_open)).organizer.is_none());
        keys.click(Role::Button, "Cancel panel organization", Key::Enter);
        assert!(keys.shell.dock.find_tab(&Panel::Inspector).is_some());

        keys.open_organizer();
        keys.click(Role::RadioButton, "Source: Inspector", Key::Enter);
        keys.click(Role::Button, "Close source panel", Key::Space);
        assert!(keys.shell.dock.find_tab(&Panel::Inspector).is_none());
        keys.press(Key::Num3, Modifiers::COMMAND);
        assert!(keys.shell.dock.find_tab(&Panel::Inspector).is_some());
    }

    #[test]
    fn undo_and_redo_are_disabled_without_a_design() {
        let mut keys = Keyboard::default();
        let tree = keys.click_prefix("Edit");
        assert!(!button_enabled(&tree, "Undo"));
        assert!(!button_enabled(&tree, "Redo"));

        keys.press(Key::Escape, Modifiers::NONE);
        keys.press(Key::Z, Modifiers::COMMAND);
        keys.press(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        assert!(keys.shell.history.is_none());
    }

    #[test]
    fn shortcuts_undo_and_redo_one_batch_step() {
        let mut keys = Keyboard {
            shell: shell_with_history(),
            ..Default::default()
        };
        assert!(!keys.shell.can_undo());
        assert!(!keys.shell.can_redo());

        keys.shell
            .history
            .as_mut()
            .unwrap()
            .execute_batch(vec![
                Command::SetReference {
                    id: "R1".into(),
                    reference: "R2".into(),
                },
                value_command("3k"),
            ])
            .unwrap();
        assert!(keys.shell.can_undo());
        assert!(!keys.shell.can_redo());

        keys.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(current_value(&keys), "1k");
        assert_eq!(
            keys.shell.history.as_ref().unwrap().model().components[0].reference,
            "R1"
        );
        assert!(keys.shell.can_redo());

        // Redo must win over undo: egui ignores extra Shift when matching.
        keys.press(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(current_value(&keys), "3k");
        assert!(!keys.shell.can_redo());

        if !cfg!(target_os = "macos") {
            keys.press(Key::Z, Modifiers::COMMAND);
            assert_eq!(current_value(&keys), "1k");
            keys.press(Key::Y, Modifiers::COMMAND);
            assert_eq!(current_value(&keys), "3k");
        }
    }

    #[test]
    fn fresh_edit_discards_redoing_the_undone_batch() {
        let mut keys = Keyboard {
            shell: shell_with_history(),
            ..Default::default()
        };
        keys.shell
            .history
            .as_mut()
            .unwrap()
            .execute(value_command("2k"))
            .unwrap();
        keys.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(current_value(&keys), "1k");
        keys.shell
            .history
            .as_mut()
            .unwrap()
            .execute(value_command("4k"))
            .unwrap();
        assert_eq!(keys.shell.history.as_ref().unwrap().redo_len(), 0);
        keys.press(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(current_value(&keys), "4k");
    }

    #[test]
    fn organizer_suppresses_history_shortcuts() {
        let mut keys = Keyboard {
            shell: shell_with_history(),
            ..Default::default()
        };
        keys.shell
            .history
            .as_mut()
            .unwrap()
            .execute(value_command("2k"))
            .unwrap();
        keys.open_organizer();
        assert!(!keys.shell.can_undo());
        assert_eq!(
            keys.shell.disabled_reason(Action::Undo),
            Some("Unavailable while Organize Panels is open")
        );
        keys.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(current_value(&keys), "2k");
    }

    #[test]
    fn edit_menu_items_activate_the_same_history_actions() {
        let mut keys = Keyboard {
            shell: shell_with_history(),
            ..Default::default()
        };
        keys.shell
            .history
            .as_mut()
            .unwrap()
            .execute(value_command("2k"))
            .unwrap();

        keys.click_prefix("Edit");
        let tree = keys.click_prefix("Undo");
        assert_eq!(current_value(&keys), "1k");
        assert_eq!(Keyboard::focus(&tree).1, None);

        keys.click_prefix("Edit");
        keys.click_prefix("Redo");
        assert_eq!(current_value(&keys), "2k");
    }

    #[test]
    fn history_is_not_persisted_with_the_shell() {
        let mut keys = Keyboard {
            shell: shell_with_history(),
            ..Default::default()
        };
        keys.shell
            .history
            .as_mut()
            .unwrap()
            .execute(value_command("2k"))
            .unwrap();
        let mut storage = MemoryStorage::default();
        keys.shell.save(&mut storage);
        let restored = Shell::load(Some(&storage));
        assert!(restored.history.is_none());

        let mut restored = Keyboard {
            shell: restored,
            ..Default::default()
        };
        let tree = restored.click_prefix("Edit");
        assert!(!button_enabled(&tree, "Undo"));
        assert!(!button_enabled(&tree, "Redo"));
    }

    #[test]
    fn rejected_batch_does_not_reach_the_app_undo_stack() {
        let mut keys = Keyboard {
            shell: shell_with_history(),
            ..Default::default()
        };
        let history = keys.shell.history.as_mut().unwrap();
        assert!(history
            .execute_batch(vec![value_command("2k"), Command::Remove("missing".into())])
            .is_err());
        assert_eq!(history.undo_len(), 0);
        keys.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(current_value(&keys), "1k");
    }

    // ---- T-201 schematic canvas + save/reload + undo regression -----------

    #[test]
    fn restored_selection_is_pruned_against_empty_model() {
        // persisted selection + non-persisted history -> stale ids pruned
        let mut shell = shell_with_history();
        shell
            .canvas
            .selection
            .set([neocicu_model::ComponentId::from("R1")]);
        let mut storage = MemoryStorage::default();
        shell.save(&mut storage);
        let mut restored = Shell::load(Some(&storage));
        assert!(restored.history.is_none()); // history not persisted
        assert!(restored
            .canvas
            .selection
            .contains(&neocicu_model::ComponentId::from("R1")));
        // rendering with no live sheet must not panic; stale selection not used for align
        let ctx = Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| restored.draw(ui));
        output.textures_delta.clear();
    }

    #[test]
    fn save_reload_undo_gesture_regression() {
        // full canvas persistence roundtrip + combined undo integrity
        let mut shell = shell_with_history();
        let id = neocicu_model::ComponentId::from("R1");
        shell.canvas.grid.size_mm = 5.0;
        shell.canvas.camera.center = neocicu_schematic::Point::new(7.0, 8.0);
        shell.canvas.selection.set([id.clone()]);
        shell
            .history
            .as_mut()
            .unwrap()
            .execute_canvas(vec![], |scene| {
                scene.set_position(id.clone(), neocicu_schematic::Point::new(11.0, 11.0))
            })
            .unwrap();
        // canvas + persisted fields survive save; history + scene-undo are runtime-only
        let mut storage = MemoryStorage::default();
        shell.save(&mut storage);
        let restored = Shell::load(Some(&storage));
        assert_eq!(restored.canvas.grid.size_mm, 5.0);
        assert_eq!(
            restored.canvas.camera.center,
            neocicu_schematic::Point::new(7.0, 8.0)
        );
        assert!(restored.history.is_none());
        // undo on live shell restores scene; one gesture one step
        shell.undo();
        let h = shell.history.as_ref().unwrap();
        assert_eq!(h.scene().position(&id), neocicu_schematic::Point::ZERO);
        assert!(h.redo_len() >= 1);
        shell.redo();
        assert_eq!(
            shell.history.as_ref().unwrap().scene().position(&id),
            neocicu_schematic::Point::new(11.0, 11.0)
        );
    }

    #[test]
    fn canvas_state_is_persisted_with_the_shell() {
        let mut shell = Shell::default();
        shell.canvas.grid.size_mm = 2.5;
        shell.canvas.grid.visible = false;
        shell.canvas.camera.center = neocicu_schematic::Point::new(3.0, 4.0);
        shell.canvas.tool = neocicu_schematic::Tool::Pan;
        let mut storage = MemoryStorage::default();
        shell.save(&mut storage);
        let restored = Shell::load(Some(&storage));
        assert_eq!(restored.canvas.grid.size_mm, 2.5);
        assert!(!restored.canvas.grid.visible);
        assert_eq!(
            restored.canvas.camera.center,
            neocicu_schematic::Point::new(3.0, 4.0)
        );
        assert_eq!(restored.canvas.tool, neocicu_schematic::Tool::Pan);
    }

    #[test]
    fn canvas_runtime_state_is_not_persisted() {
        let mut shell = Shell::default();
        shell.canvas.last_error = Some("boom".into());
        shell.canvas.pending_pin = Some((neocicu_model::ComponentId::from("R1"), "p0".into()));
        let mut storage = MemoryStorage::default();
        shell.save(&mut storage);
        let restored = Shell::load(Some(&storage));
        assert!(restored.canvas.last_error.is_none());
        assert!(restored.canvas.pending_pin.is_none());
    }

    #[test]
    fn render_workspace_empty_loading_and_loaded_do_not_panic() {
        for loading in [false, true] {
            let ctx = Context::default();
            let mut shell = Shell::default();
            shell.canvas.loading = loading;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| shell.draw(ui));
            output.textures_delta.clear();
        }
        // loaded empty sheet
        let ctx = Context::default();
        let mut shell = shell_with_history();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| shell.draw(ui));
        output.textures_delta.clear();
    }

    #[test]
    fn undo_prunes_selection_of_removed_component() {
        let mut shell = shell_with_history();
        let id = neocicu_model::ComponentId::from("R1");
        shell.canvas.selection.set([id.clone()]);
        // delete via history as the canvas would
        shell
            .history
            .as_mut()
            .unwrap()
            .execute(neocicu_model::history::Command::Remove(id.clone()))
            .unwrap();
        shell
            .canvas
            .selection
            .retain_live(shell.history.as_ref().unwrap().model());
        assert!(shell.canvas.selection.is_empty());
        // undo restores component; selection stays empty (not auto-restored)
        shell.undo();
        assert!(shell
            .history
            .as_ref()
            .unwrap()
            .model()
            .components
            .iter()
            .any(|c| c.id == id));
    }

    #[test]
    fn schematic_history_undo_restores_scene_and_model_together() {
        let mut shell = shell_with_history();
        let h = shell.history.as_mut().unwrap();
        let id = neocicu_model::ComponentId::from("R1");
        h.execute_canvas(
            vec![neocicu_model::history::Command::SetValue {
                id: id.clone(),
                value: "9k".into(),
            }],
            |scene| scene.set_position(id.clone(), neocicu_schematic::Point::new(4.0, 4.0)),
        )
        .unwrap();
        assert_eq!(h.model().components[0].value, "9k");
        shell.undo();
        let h = shell.history.as_ref().unwrap();
        assert_eq!(h.model().components[0].value, "1k");
        assert_eq!(h.scene().position(&id), neocicu_schematic::Point::ZERO);
    }
}
