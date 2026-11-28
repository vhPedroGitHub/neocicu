use eframe::egui::{self, Button, Context, Key, KeyboardShortcut, Modifiers, ThemePreference, Ui};
use egui_dock::DockState;
use serde::{Deserialize, Serialize};

use crate::dock::{self, Panel};
use crate::organizer::Organizer;

const STORAGE_KEY: &str = "neocicu.shell.v1";

pub(crate) fn run() -> eframe::Result {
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

#[derive(Deserialize, Serialize)]
struct Shell {
    dock: DockState<Panel>,
    theme: ThemePreference,
    units: Units,
    #[serde(skip)]
    organizer: Option<Organizer>,
    #[serde(skip)]
    restore_organizer_focus: bool,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            dock: dock::default_layout(),
            theme: ThemePreference::System,
            units: Units::default(),
            organizer: None,
            restore_organizer_focus: false,
        }
    }
}

impl Shell {
    fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage
            .and_then(|storage| eframe::get_value::<Self>(storage, STORAGE_KEY))
            .filter(|shell| shell.dock.find_tab(&Panel::Workspace).is_some())
            .unwrap_or_default()
    }

    fn apply(&mut self, ctx: &Context, action: Action) {
        match action {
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
            ui.menu_button("File", |ui| self.action_button(ui, Action::Quit, true));
            ui.menu_button("View", |ui| {
                for action in PANEL_ACTIONS {
                    self.action_button(ui, action, true);
                }
                ui.separator();
                ui.menu_button("Theme", |ui| {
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
                ui.menu_button("Display Units", |ui| {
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
                ui.menu_button("UI Zoom", egui::gui_zoom::zoom_menu_buttons);
                self.action_button(ui, Action::ResetLayout, true);
            });
            ui.menu_button("Help", |ui| {
                self.action_button(ui, Action::Show(Panel::KeyboardHelp), true);
                ui.separator();
                ui.label(format!("Neocicu {}", env!("CARGO_PKG_VERSION")));
            });
        });
    }

    fn action_button(&mut self, ui: &mut Ui, action: Action, in_menu: bool) {
        let shortcut = ui.ctx().format_shortcut(&action.shortcut());
        let response = if in_menu {
            ui.add(Button::new(action.label()).shortcut_text(shortcut))
        } else {
            ui.button(action.label()).on_hover_text(shortcut)
        };
        if response.clicked() {
            if in_menu {
                ui.close();
            }
            self.apply(ui.ctx(), action);
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        if self.organizer.is_none() {
            for action in ACTIONS {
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
                    let response = ui.button(action.label()).on_hover_text(shortcut);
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
                ui.label("No project open");
                ui.separator();
                ui.label(format!("Display units: {}", self.units.label()));
                ui.separator();
                ui.label(format!("UI zoom: {:.0}%", ui.ctx().zoom_factor() * 100.0));
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if self.organizer.is_some() {
                ui.disable();
            }
            dock::draw(ui, &mut self.dock);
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
    Show(Panel),
    Organize,
    ResetLayout,
    Quit,
}

const PANEL_ACTIONS: [Action; 4] = [
    Action::Show(Panel::Project),
    Action::Show(Panel::Workspace),
    Action::Show(Panel::Inspector),
    Action::Show(Panel::Activity),
];
const ACTIONS: [Action; 8] = [
    PANEL_ACTIONS[0],
    PANEL_ACTIONS[1],
    PANEL_ACTIONS[2],
    PANEL_ACTIONS[3],
    Action::Organize,
    Action::Show(Panel::KeyboardHelp),
    Action::ResetLayout,
    Action::Quit,
];

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Show(panel) => panel.title(),
            Self::Organize => "Organize Panels",
            Self::ResetLayout => "Reset Layout",
            Self::Quit => "Quit",
        }
    }

    const fn shortcut(self) -> KeyboardShortcut {
        let (modifiers, key) = match self {
            Self::Show(Panel::Project) => (Modifiers::COMMAND, Key::Num1),
            Self::Show(Panel::Workspace) => (Modifiers::COMMAND, Key::Num2),
            Self::Show(Panel::Inspector) => (Modifiers::COMMAND, Key::Num3),
            Self::Show(Panel::Activity) => (Modifiers::COMMAND, Key::Num4),
            Self::Organize => (Modifiers::COMMAND, Key::Num5),
            Self::Show(Panel::KeyboardHelp) => (Modifiers::NONE, Key::F1),
            Self::ResetLayout => (Modifiers::COMMAND, Key::Num9),
            Self::Quit => (Modifiers::COMMAND, Key::Q),
        };
        KeyboardShortcut::new(modifiers, key)
    }
}

pub(crate) fn keyboard_help(ui: &mut Ui) {
    ui.heading("Keyboard Help");
    ui.label("Tab or Shift+Tab moves focus. Enter or Space activates the focused control.");
    ui.label("Use the arrow keys on a focused divider to resize the adjoining panels.");
    ui.label(
        "Open Organize Panels to activate or close a panel, group tabs, or move a panel. \
         Press Escape to cancel without changing the layout.",
    );
    ui.label("UI zoom shortcuts are listed under View → UI Zoom.");
    ui.separator();
    for action in ACTIONS {
        ui.label(format!(
            "{}: {}",
            action.label(),
            ui.ctx().format_shortcut(&action.shortcut())
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use eframe::egui::accesskit::{Role, TreeUpdate};
    use eframe::App as _;
    use egui_dock::{Node, NodeIndex, NodePath};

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

    #[test]
    fn persistence_restores_modified_layout_and_preferences() {
        let mut shell = Shell {
            theme: ThemePreference::Light,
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
        assert_eq!(restored.units.label(), "in");
        assert!(restored.dock.find_tab(&Panel::Activity).is_none());
        let Node::Horizontal(split) = &restored.dock.main_surface()[root] else {
            panic!("expected a restored left/right split");
        };
        assert_eq!(split.fraction, 0.35);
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
                self.frame(vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                }]);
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
}
