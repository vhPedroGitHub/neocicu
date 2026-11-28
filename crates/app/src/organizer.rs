use eframe::egui::{self, Context, Id, Modal, Response, Ui};
use egui_dock::{DockState, Split};

use crate::dock::{self, Panel, Placement};

pub(crate) struct Organizer {
    source: Panel,
    destination: Option<Panel>,
    focus_source: bool,
}

#[derive(Clone, Copy)]
enum Command {
    Activate,
    Close,
    Move(Placement),
    Cancel,
}

impl Organizer {
    pub(crate) fn new(dock: &DockState<Panel>) -> Self {
        let source = dock
            .focused_leaf()
            .and_then(|path| dock.leaf(path).ok())
            .and_then(|leaf| leaf.tabs.get(leaf.active.0))
            .copied()
            .unwrap_or(Panel::Workspace);
        Self {
            source,
            destination: None,
            focus_source: true,
        }
    }

    /// Returns whether to dismiss the organizer. Only an action button edits the dock.
    pub(crate) fn show(&mut self, ctx: &Context, dock: &mut DockState<Panel>) -> bool {
        let id = Id::unique("panel-organizer");
        let response = Modal::new(id)
            .area(Modal::default_area(id).accessible_name("Organize Panels"))
            .show(ctx, |ui| {
                let bounds = ctx.content_rect();
                ui.set_width((bounds.width() - 32.0).clamp(1.0, 480.0));
                egui::ScrollArea::vertical()
                    .max_height((bounds.height() - 32.0).max(1.0))
                    .show(ui, |ui| self.controls(ui, dock))
                    .inner
            });
        match response.inner {
            Some(Command::Activate) => dock::show_panel(dock, self.source),
            Some(Command::Close) => {
                if let Some(path) = dock
                    .find_tab(&self.source)
                    .filter(|_| self.source.can_close())
                {
                    dock.remove_tab(path);
                }
            }
            Some(Command::Move(placement)) => {
                if let Some(destination) = self.destination {
                    dock::move_panel(dock, self.source, destination, placement);
                }
            }
            Some(Command::Cancel) => {}
            None => return response.should_close(),
        }
        true
    }

    fn controls(&mut self, ui: &mut Ui, dock: &DockState<Panel>) -> Option<Command> {
        let panels = || {
            Panel::ALL
                .into_iter()
                .filter(|panel| dock.find_tab(panel).is_some())
        };
        let mut command = None;
        ui.heading("Organize Panels");
        ui.label("Pick a source panel. To move it, also pick a destination and a placement.");
        ui.strong("Source panel");
        ui.horizontal_wrapped(|ui| {
            for panel in panels() {
                let response = ui.radio_value(
                    &mut self.source,
                    panel,
                    format!("Source: {}", panel.title()),
                );
                if self.focus_source && self.source == panel {
                    response.request_focus();
                    self.focus_source = false;
                }
                follow_focus(&response);
            }
        });
        if self.destination == Some(self.source) {
            self.destination = None;
        }
        ui.horizontal_wrapped(|ui| {
            if clicked(ui.button("Activate source panel")) {
                command = Some(Command::Activate);
            }
            if clicked(ui.add_enabled(
                self.source.can_close(),
                egui::Button::new("Close source panel"),
            )) {
                command = Some(Command::Close);
            }
        });
        ui.separator();
        ui.strong("Destination panel");
        ui.horizontal_wrapped(|ui| {
            for panel in panels() {
                let label = format!("Destination: {}", panel.title());
                let selected = self.destination == Some(panel);
                if clicked(ui.add_enabled(
                    panel != self.source,
                    egui::RadioButton::new(selected, label),
                )) {
                    self.destination = Some(panel);
                }
            }
        });
        ui.label("Group to share a tab bar, or move to a separate pane.");
        ui.add_enabled_ui(self.destination.is_some(), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, placement) in [
                    ("Group before destination tab", Placement::Before),
                    ("Group after destination tab", Placement::After),
                    ("Move left of destination", Placement::Split(Split::Left)),
                    ("Move right of destination", Placement::Split(Split::Right)),
                    ("Move above destination", Placement::Split(Split::Above)),
                    ("Move below destination", Placement::Split(Split::Below)),
                ] {
                    if clicked(ui.button(label)) {
                        command = Some(Command::Move(placement));
                    }
                }
            });
        });
        if clicked(ui.button("Cancel panel organization")) {
            command = Some(Command::Cancel);
        }
        command
    }
}

fn follow_focus(response: &Response) {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
}

fn clicked(response: Response) -> bool {
    follow_focus(&response);
    response.clicked()
}
