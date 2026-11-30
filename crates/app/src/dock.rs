use eframe::egui::{self, Id, Ui, WidgetText};
use egui_dock::{DockArea, DockState, NodeIndex, Split, TabIndex, TabInsert, TabViewer};
use neocicu_d3::{OrbitCamera, RenderQuality};
use neocicu_schematic::{Canvas, SchematicHistory};
use serde::{Deserialize, Serialize};

use crate::app::Language;
use crate::schematic_canvas::{self, ActivityLog};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub(crate) enum Panel {
    Project,
    Workspace,
    Inspector,
    Activity,
    KeyboardHelp,
    View3d,
}

impl Panel {
    pub(crate) const ALL: [Self; 6] = [
        Self::Project,
        Self::Workspace,
        Self::Inspector,
        Self::Activity,
        Self::KeyboardHelp,
        Self::View3d,
    ];

    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Workspace => "Workspace",
            Self::Inspector => "Inspector",
            Self::Activity => "Activity",
            Self::KeyboardHelp => "Keyboard Help",
            Self::View3d => "3D View",
        }
    }

    pub(crate) fn localized_title(self, language: Language) -> &'static str {
        match self {
            Self::Project => language.text("Project", "Proyecto"),
            Self::Workspace => language.text("Workspace", "Espacio de trabajo"),
            Self::Inspector => language.text("Inspector", "Inspector"),
            Self::Activity => language.text("Activity", "Actividad"),
            Self::KeyboardHelp => language.text("Keyboard Help", "Ayuda de teclado"),
            Self::View3d => language.text("3D View", "Vista 3D"),
        }
    }

    pub(crate) const fn can_close(self) -> bool {
        !matches!(self, Self::Workspace)
    }
}

pub(crate) fn default_layout() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Workspace]);
    let tree = dock.main_surface_mut();
    let [center, _] = tree.split_left(NodeIndex::root(), 0.78, vec![Panel::Project]);
    let [workspace, _] = tree.split_right(center, 0.72, vec![Panel::Inspector]);
    tree.split_below(workspace, 0.78, vec![Panel::Activity]);
    dock
}

pub(crate) fn show_panel(dock: &mut DockState<Panel>, panel: Panel) {
    if dock.find_tab(&panel).is_none() {
        if let Some(workspace) = dock.find_tab(&Panel::Workspace) {
            dock.set_focused_node_and_surface(workspace.node_path());
        }
        dock.push_to_focused_leaf(panel);
    }
    if let Some(path) = dock.find_tab(&panel) {
        let _ = dock.set_active_tab(path);
        dock.set_focused_node_and_surface(path.node_path());
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Placement {
    Before,
    After,
    Split(Split),
}

pub(crate) fn move_panel(
    dock: &mut DockState<Panel>,
    source: Panel,
    destination: Panel,
    placement: Placement,
) {
    if source == destination {
        return;
    }
    let (Some(from), Some(to)) = (dock.find_tab(&source), dock.find_tab(&destination)) else {
        return;
    };
    let insert = match placement {
        Placement::Split(direction) => TabInsert::Split(direction),
        Placement::Before | Placement::After => {
            // `move_tab` removes the source before inserting, shifting later tabs
            // when reordering within the same group.
            let shifted = from.node_path() == to.node_path() && from.tab.0 < to.tab.0;
            let index = to.tab.0 - usize::from(shifted);
            TabInsert::Insert(TabIndex(
                index + usize::from(matches!(placement, Placement::After)),
            ))
        }
    };
    dock.move_tab(from, (to.node_path(), insert));
    show_panel(dock, source);
}

/// Shared render context handed to panels (schematic canvas needs history +
/// canvas + activity; Inspector/Project read the same).
pub(crate) struct DockContext<'a> {
    pub history: &'a mut Option<SchematicHistory>,
    pub canvas: &'a mut Canvas,
    pub activity: &'a mut ActivityLog,
    pub camera_3d: &'a mut OrbitCamera,
    pub quality_3d: &'a mut RenderQuality,
    pub language: Language,
}

pub(crate) fn draw(ui: &mut Ui, dock: &mut DockState<Panel>, ctx: DockContext<'_>) {
    let mut tabs = ShellTabs { ctx: Some(ctx) };
    DockArea::new(dock)
        .id(Id::unique("neocicu-dock"))
        .style(egui_dock::Style::from_egui(ui.style()))
        .show_secondary_button_hint(false)
        .show_leaf_close_all_buttons(false)
        .show_leaf_collapse_buttons(false)
        .show_inside(ui, &mut tabs);
}

struct ShellTabs<'a> {
    ctx: Option<DockContext<'a>>,
}

impl TabViewer for ShellTabs<'_> {
    type Tab = Panel;

    fn id(&mut self, tab: &mut Panel) -> Id {
        Id::unique(*tab)
    }

    fn title(&mut self, tab: &mut Panel) -> WidgetText {
        tab.localized_title(
            self.ctx
                .as_ref()
                .expect("dock context is available")
                .language,
        )
        .into()
    }

    fn is_closeable(&self, tab: &Panel) -> bool {
        tab.can_close()
    }

    fn allowed_in_windows(&self, _tab: &mut Panel) -> bool {
        false
    }

    fn scroll_bars(&self, _tab: &Panel) -> [bool; 2] {
        [false, true]
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Panel) {
        egui::Frame::new()
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| match tab {
                Panel::Workspace => {
                    if let Some(ctx) = self.ctx.as_mut() {
                        // Workspace fills remaining space; no scrollbars.
                        schematic_canvas::render_workspace(
                            ui,
                            ctx.history,
                            ctx.canvas,
                            ctx.activity,
                        );
                    } else {
                        ui.label("Workspace unavailable.");
                    }
                }
                Panel::Project => {
                    if let Some(ctx) = self.ctx.as_mut() {
                        schematic_canvas::render_project(ui, ctx.history, ctx.canvas, ctx.activity);
                    }
                }
                Panel::Inspector => {
                    if let Some(ctx) = self.ctx.as_mut() {
                        schematic_canvas::render_inspector(ui, ctx.history.as_ref(), ctx.canvas);
                    } else {
                        ui.heading("Inspector");
                        ui.label("Nothing is selected.");
                    }
                }
                Panel::Activity => {
                    if let Some(ctx) = self.ctx.as_mut() {
                        schematic_canvas::render_activity(ui, ctx.activity, ctx.canvas);
                    }
                }
                Panel::KeyboardHelp => crate::app::keyboard_help(
                    ui,
                    self.ctx
                        .as_ref()
                        .expect("dock context is available")
                        .language,
                ),
                Panel::View3d => {
                    if let Some(ctx) = self.ctx.as_mut() {
                        render_3d(ui, ctx.camera_3d, ctx.quality_3d);
                    }
                }
            });
    }
}

fn render_3d(ui: &mut Ui, camera: &mut OrbitCamera, quality: &mut RenderQuality) {
    ui.horizontal(|ui| {
        ui.heading("3D View");
        ui.separator();
        egui::ComboBox::from_label("Quality")
            .selected_text(match quality {
                RenderQuality::Draft => "Draft",
                RenderQuality::Balanced => "Balanced",
                RenderQuality::High => "High",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(quality, RenderQuality::Draft, "Draft");
                ui.selectable_value(quality, RenderQuality::Balanced, "Balanced");
                ui.selectable_value(quality, RenderQuality::High, "High");
            });
    });
    ui.label("Drag to orbit · scroll to zoom");
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::drag());
    if response.dragged() {
        let delta = response.drag_delta();
        camera.orbit([delta.x, delta.y]);
    }
    if response.hovered() {
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if scroll != 0.0 {
            camera.zoom(scroll);
        }
    }
    let painter = ui.painter_at(rect);
    let rect_size = rect.size();
    let size = [rect_size.x, rect_size.y];
    let vertices = [
        [-1.0, -0.65, -0.7],
        [1.0, -0.65, -0.7],
        [1.0, 0.65, -0.7],
        [-1.0, 0.65, -0.7],
        [-1.0, -0.65, 0.7],
        [1.0, -0.65, 0.7],
        [1.0, 0.65, 0.7],
        [-1.0, 0.65, 0.7],
    ];
    let points: Vec<_> = vertices
        .iter()
        .map(|p| {
            let projected = camera.project(*p, size);
            rect.min + egui::vec2(projected[0], projected[1])
        })
        .collect();
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let light = egui::Color32::from_rgb(105, 190, 235);
    for (index, (a, b)) in edges.into_iter().enumerate() {
        let shade = if index < 4 {
            light
        } else {
            egui::Color32::from_rgb(60, 125, 170)
        };
        painter.line_segment([points[a], points[b]], egui::Stroke::new(2.0, shade));
    }
    let _detail_budget = quality.segments();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_panel_reopens_and_activates_without_duplicates() {
        let mut dock = default_layout();
        let inspector = dock.find_tab(&Panel::Inspector).unwrap();
        assert_eq!(dock.remove_tab(inspector), Some(Panel::Inspector));

        show_panel(&mut dock, Panel::Inspector);
        show_panel(&mut dock, Panel::Inspector);
        assert_eq!(
            dock.iter_all_tabs()
                .filter(|(_, panel)| **panel == Panel::Inspector)
                .count(),
            1
        );
        let inspector = dock.find_tab(&Panel::Inspector).unwrap();
        let workspace = dock.find_tab(&Panel::Workspace).unwrap();
        assert_eq!(inspector.node_path(), workspace.node_path());
        assert_eq!(
            dock.leaf(inspector.node_path()).unwrap().active,
            inspector.tab
        );
    }
}
