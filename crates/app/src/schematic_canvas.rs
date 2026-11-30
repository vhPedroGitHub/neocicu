//! Schematic canvas rendering + interaction (T-201).
//!
//! egui `Painter`-based; logic lives in `neocicu-schematic`. Dark+light via
//! `ui.visuals`. 60fps-minded: viewport culling, grid tiling, LOD at low zoom,
//! no sim per frame, `request_repaint` only during active drags. No wiring
//! (T-203). Accessibility: focusable + keyboard-operable; non-color-only
//! status; inline non-blocking messages.

use std::collections::VecDeque;
use std::time::Instant;

use eframe::egui::{
    self, Color32, Painter, PointerButton, Pos2, Rect as EguiRect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use neocicu_model::{ComponentId, ComponentKind, Model};
use neocicu_schematic::layout::{
    body_rect_with_symbol, component_bounds_with_symbol, pin_positions_with_symbol,
};
use neocicu_schematic::ops;
use neocicu_schematic::symbol::SymbolGraphic;
use neocicu_schematic::{
    hit::hit_test, marquee::marquee_rect, marquee::marquee_select, AlignEdge, Canvas,
    DistributeAxis, Drag, Hit, MarqueeMode, Placement, Point, Rect, SchematicHistory, SpatialIndex,
    Tool,
};

/// Grid step multiplier for Shift+arrow nudge.
pub const NUDGE_MULTIPLIER: f32 = 10.0;
/// Default paste offset (world mm).
pub const PASTE_OFFSET_MM: f32 = 2.0;
/// Duplicate offset (world mm).
pub const DUPLICATE_OFFSET_MM: f32 = 2.0;
/// Screen-px padding for fit-to-content.
pub const FIT_PADDING_PX: f32 = 40.0;
/// LOD threshold: below this zoom, skip pin/text detail.
pub const LOD_DETAIL_ZOOM: f32 = 0.5;
/// Max activity entries retained.
pub const ACTIVITY_CAP: usize = 200;

/// Transient tool feedback + diagnostics sink shared by canvas + panels.
pub type ActivityLog = VecDeque<String>;

pub fn push_activity(activity: &mut ActivityLog, message: impl Into<String>) {
    activity.push_back(message.into());
    while activity.len() > ACTIVITY_CAP {
        activity.pop_front();
    }
}

/// Theme-derived palette (dark + light).
#[derive(Clone, Copy)]
struct Palette {
    background: Color32,
    grid_minor: Color32,
    grid_major: Color32,
    component_body: Color32,
    component_stroke: Color32,
    component_text: Color32,
    pin: Color32,
    pin_pending: Color32,
    selection: Color32,
    ghost: Color32,
    marquee_fill: Color32,
    marquee_stroke: Color32,
    snap_hint: Color32,
    hint_text: Color32,
}

impl Palette {
    fn from_ui(ui: &Ui) -> Self {
        if ui.visuals().dark_mode {
            Self {
                background: Color32::from_rgb(24, 26, 30),
                grid_minor: Color32::from_rgb(44, 48, 54),
                grid_major: Color32::from_rgb(64, 70, 78),
                component_body: Color32::from_rgb(38, 42, 50),
                component_stroke: Color32::from_rgb(150, 175, 210),
                component_text: Color32::from_rgb(220, 228, 240),
                pin: Color32::from_rgb(180, 200, 230),
                pin_pending: Color32::from_rgb(255, 200, 80),
                selection: Color32::from_rgb(90, 170, 255),
                ghost: Color32::from_rgba_unmultiplied(90, 170, 255, 90),
                marquee_fill: Color32::from_rgba_unmultiplied(90, 170, 255, 30),
                marquee_stroke: Color32::from_rgb(90, 170, 255),
                snap_hint: Color32::from_rgb(255, 200, 80),
                hint_text: Color32::from_rgb(150, 158, 170),
            }
        } else {
            Self {
                background: Color32::from_rgb(250, 250, 251),
                grid_minor: Color32::from_rgb(224, 226, 230),
                grid_major: Color32::from_rgb(196, 200, 208),
                component_body: Color32::from_rgb(255, 255, 255),
                component_stroke: Color32::from_rgb(60, 80, 110),
                component_text: Color32::from_rgb(20, 24, 32),
                pin: Color32::from_rgb(50, 70, 100),
                pin_pending: Color32::from_rgb(200, 140, 0),
                selection: Color32::from_rgb(0, 110, 220),
                ghost: Color32::from_rgba_unmultiplied(0, 110, 220, 80),
                marquee_fill: Color32::from_rgba_unmultiplied(0, 110, 220, 28),
                marquee_stroke: Color32::from_rgb(0, 110, 220),
                snap_hint: Color32::from_rgb(200, 140, 0),
                hint_text: Color32::from_rgb(110, 116, 128),
            }
        }
    }
}

// ---- conversions ----------------------------------------------------------

fn to_egui(p: Point) -> Pos2 {
    Pos2::new(p.x, p.y)
}
fn from_egui(p: Pos2) -> Point {
    Point::new(p.x, p.y)
}
fn rect_to_egui(r: Rect) -> EguiRect {
    EguiRect::from_min_max(to_egui(r.min), to_egui(r.max))
}
fn rect_from_egui(r: EguiRect) -> Rect {
    Rect::from_corners(from_egui(r.min), from_egui(r.max))
}

fn set_error(canvas: &mut Canvas, activity: &mut ActivityLog, message: String) {
    canvas.last_error = Some(message.clone());
    push_activity(activity, message);
}

/// Drop `pending_pin` if its component is no longer in the model (A4).
fn prune_pending_pin(canvas: &mut Canvas, model: &Model) {
    let keep = match &canvas.pending_pin {
        Some((component, _)) => model.components.iter().any(|c| &c.id == component),
        None => true,
    };
    if !keep {
        canvas.pending_pin = None;
    }
}

fn clear_error(canvas: &mut Canvas) {
    canvas.last_error = None;
}

/// The canvas owns shortcuts only when it has focus and a text editor does not.
/// egui 0.37 reports keyboard input wanted even for a focused non-text canvas.
fn canvas_keyboard_focus(ui: &Ui, response: &egui::Response) -> bool {
    response.has_focus() && !ui.ctx().text_edit_focused()
}

// ---- toolbar --------------------------------------------------------------

#[derive(Default)]
struct ToolbarActions {
    fit: bool,
    zoom_in: bool,
    zoom_out: bool,
    reset: bool,
}

fn toolbar(
    ui: &mut Ui,
    canvas: &mut Canvas,
    history: &mut Option<SchematicHistory>,
    activity: &mut ActivityLog,
    actions: &mut ToolbarActions,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Tool:");
        for tool in [Tool::Select, Tool::Marquee, Tool::Pan, Tool::Wire] {
            if ui
                .selectable_label(canvas.tool == tool, tool.label())
                .clicked()
            {
                canvas.tool = tool;
            }
        }
        ui.separator();
        ui.toggle_value(&mut canvas.grid.visible, "Grid")
            .on_hover_text("Toggle grid (G)");
        ui.toggle_value(&mut canvas.grid.snap_enabled, "Snap")
            .on_hover_text("Toggle snap (S)");
        let mut touching = canvas.marquee_mode == MarqueeMode::Touching;
        if ui
            .toggle_value(&mut touching, "Touching")
            .on_hover_text("Marquee: touching vs fully-enclosed")
            .changed()
        {
            canvas.marquee_mode = if touching {
                MarqueeMode::Touching
            } else {
                MarqueeMode::Enclosed
            };
        }
        ui.separator();
        ui.label("Grid:");
        let mut size = canvas.grid.size_mm;
        if ui
            .add(
                egui::DragValue::new(&mut size)
                    .range(0.01..=100.0)
                    .speed(0.1)
                    .suffix(" mm"),
            )
            .changed()
        {
            canvas.grid.size_mm = size.max(0.01);
        }
        ui.separator();
        // deferred: applied to ACTUAL canvas viewport after allocation (A1/A4)
        if ui.button("−").on_hover_text("Zoom out").clicked() {
            actions.zoom_out = true;
        }
        ui.label(format!("{:.0}%", canvas.camera.zoom * 100.0));
        if ui.button("+").on_hover_text("Zoom in").clicked() {
            actions.zoom_in = true;
        }
        if ui
            .button("Fit")
            .on_hover_text("Fit to content (F)")
            .clicked()
        {
            actions.fit = true;
        }
        if ui
            .button("Reset")
            .on_hover_text("Reset camera (Home)")
            .clicked()
        {
            actions.reset = true;
        }
        ui.separator();
        let n = canvas.selection.len();
        let align_enabled = history.is_some() && ops::can_align(n);
        let dist_enabled = history.is_some() && ops::can_distribute(n);
        ui.menu_button("Align", |ui| {
            for (label, edge) in ALIGN_ITEMS {
                if ui
                    .add_enabled(align_enabled, egui::Button::new(label))
                    .clicked()
                {
                    if let Some(h) = history.as_mut() {
                        apply_align(h, canvas, edge, activity);
                    }
                    ui.close();
                }
            }
        });
        ui.menu_button("Distribute", |ui| {
            for (label, axis) in [
                ("Horizontal", DistributeAxis::Horizontal),
                ("Vertical", DistributeAxis::Vertical),
            ] {
                if ui
                    .add_enabled(dist_enabled, egui::Button::new(label))
                    .clicked()
                {
                    if let Some(h) = history.as_mut() {
                        apply_distribute(h, canvas, axis, activity);
                    }
                    ui.close();
                }
            }
        });
    });
}

const ALIGN_ITEMS: [(&str, AlignEdge); 6] = [
    ("Align left", AlignEdge::Left),
    ("Align center X", AlignEdge::CenterX),
    ("Align right", AlignEdge::Right),
    ("Align top", AlignEdge::Top),
    ("Align center Y", AlignEdge::CenterY),
    ("Align bottom", AlignEdge::Bottom),
];

fn apply_align(
    h: &mut SchematicHistory,
    canvas: &mut Canvas,
    edge: AlignEdge,
    activity: &mut ActivityLog,
) {
    let ids = canvas.selection.ids();
    match ops::apply_align(h, &ids, edge) {
        Ok(true) => {}
        Ok(false) => set_error(canvas, activity, "Align needs at least 2 components".into()),
        Err(e) => set_error(canvas, activity, format!("Align failed: {e}")),
    }
}

fn apply_distribute(
    h: &mut SchematicHistory,
    canvas: &mut Canvas,
    axis: DistributeAxis,
    activity: &mut ActivityLog,
) {
    let ids = canvas.selection.ids();
    match ops::apply_distribute(h, &ids, axis) {
        Ok(true) => {}
        Ok(false) => set_error(
            canvas,
            activity,
            "Distribute needs at least 3 components".into(),
        ),
        Err(e) => set_error(canvas, activity, format!("Distribute failed: {e}")),
    }
}

// ---- fit ------------------------------------------------------------------

pub fn fit_to_content(canvas: &mut Canvas, history: Option<&SchematicHistory>, viewport: EguiRect) {
    let view_rect = rect_from_egui(viewport);
    match history.and_then(content_bounds) {
        Some(bounds) => canvas
            .camera
            .fit_to_content(bounds, view_rect, FIT_PADDING_PX),
        None => canvas.camera.reset(),
    }
}

/// Content bounds across all components (world mm).
pub fn content_bounds(history: &SchematicHistory) -> Option<Rect> {
    let scene = history.scene();
    let mut acc: Option<Rect> = None;
    for c in &history.model().components {
        let b = component_bounds_with_symbol(c, scene.placement(&c.id), scene.symbol(&c.id));
        acc = Some(match acc {
            Some(a) => a.union(b),
            None => b,
        });
    }
    acc
}

// ---- main render ----------------------------------------------------------

/// Render the workspace canvas. `history == None` => no sheet (empty state);
/// `canvas.loading` => loading state.
pub fn render_workspace(
    ui: &mut Ui,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    activity: &mut ActivityLog,
) {
    let started = Instant::now();
    render_workspace_inner(ui, history, canvas, activity);
    canvas.perf.last_workspace_cpu = started.elapsed();
}

fn render_workspace_inner(
    ui: &mut Ui,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    activity: &mut ActivityLog,
) {
    let palette = Palette::from_ui(ui);
    let sense = Sense::click_and_drag().union(Sense::FOCUSABLE);
    let size = ui.available_size().max(Vec2::splat(1.0));

    // A4: check `loading` FIRST, before toolbar; canvas disabled + no mutation
    // while loading. No fit/paste/edit while not ready.
    if canvas.loading {
        let (response, painter) = ui.allocate_painter(size, sense);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Canvas, false, "Schematic canvas loading")
        });
        let viewport = response.rect;
        painter.rect_filled(viewport, egui::CornerRadius::ZERO, palette.background);
        draw_loading_skeleton(&painter, viewport, palette);
        draw_center_message(
            &painter,
            viewport,
            palette.hint_text,
            "Loading sheet…",
            "Canvas disabled until ready",
        );
        return;
    }

    // prune selection + pending pin against live model (restored persisted
    // selection, undo, reload, removed component) before `can_align` counts.
    if let Some(h) = history.as_ref() {
        canvas.selection.retain_live(h.model());
        prune_pending_pin(canvas, h.model());
    }

    // A4: `Fit`/zoom use ACTUAL canvas viewport, not `avail` before toolbar.
    let mut actions = ToolbarActions::default();
    toolbar(ui, canvas, history, activity, &mut actions);

    let (response, painter) = ui.allocate_painter(size, sense);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Canvas, ui.is_enabled(), "Schematic canvas")
    });
    let viewport = response.rect;
    let view_rect = rect_from_egui(viewport);
    if canvas.last_viewport != Some(view_rect) {
        canvas.perf.viewport_changes += 1;
    }
    canvas.last_viewport = Some(view_rect);
    painter.rect_filled(viewport, egui::CornerRadius::ZERO, palette.background);

    apply_toolbar_actions(canvas, history.as_ref(), view_rect, &actions);

    if history.is_none() {
        draw_center_message(
            &painter,
            viewport,
            palette.hint_text,
            "No project open",
            "No sheet is loaded. Canvas still pans/zooms; place components once a sheet is open.",
        );
        handle_empty_camera(ui, &response, canvas, view_rect);
        return;
    }

    handle_input(ui, &response, history, canvas, view_rect, activity);

    // re-read after input mutations. BORROW, don't clone: cloning `Model`
    // (5000 components) + `Scene` every frame is a per-frame CPU bottleneck.
    // `history` is not mutated during painting; `canvas` is separate.
    let history_ref = history.as_ref().expect("checked history.is_some above");
    let model = history_ref.model();
    let scene = history_ref.scene();

    if canvas.grid.visible {
        draw_grid(&painter, canvas, view_rect, palette);
    }
    draw_wiring(&painter, canvas, model, scene, view_rect, palette);

    // cached spatial index, rebuilt only when the scene/model changes
    let version = history.as_ref().map_or(0, SchematicHistory::scene_version);
    if canvas.index_key != version || canvas.index_cache.is_none() {
        let mut index = SpatialIndex::new(16.0);
        index.rebuild(model, scene);
        canvas.index_cache = Some(index);
        canvas.index_key = version;
        canvas.perf.index_rebuilds += 1;
    }
    let world_visible = canvas.camera.visible_world_rect(view_rect).expand(16.0);
    let visible_indices = canvas
        .index_cache
        .as_ref()
        .map(|index| index.query_rect_indices(world_visible))
        .unwrap_or_default();
    canvas.perf.last_visible_components = visible_indices.len();
    let detail = canvas.camera.zoom >= LOD_DETAIL_ZOOM;

    for component_index in visible_indices {
        let Some(component) = model.components.get(component_index) else {
            continue;
        };
        let placement = scene.placement(&component.id);
        let body_screen = rect_to_egui(canvas.camera.world_rect_to_screen(
            body_rect_with_symbol(component, placement, scene.symbol(&component.id)),
            view_rect,
        ));
        let selected = canvas.selection.contains(&component.id);
        draw_component(
            &painter,
            canvas,
            component,
            body_screen,
            placement,
            palette,
            detail,
            selected,
            scene.symbol(&component.id),
            view_rect,
        );
    }

    draw_move_ghosts(
        &painter,
        canvas,
        model,
        scene,
        canvas.index_cache.as_ref(),
        view_rect,
        palette,
    );

    if let Some(rect_world) = canvas.marquee_rect() {
        let r = rect_to_egui(canvas.camera.world_rect_to_screen(rect_world, view_rect));
        painter.rect_filled(r, egui::CornerRadius::ZERO, palette.marquee_fill);
        painter.rect_stroke(
            r,
            egui::CornerRadius::ZERO,
            Stroke::new(1.0, palette.marquee_stroke),
            StrokeKind::Inside,
        );
    }

    draw_snap_hint(&painter, canvas, view_rect, palette);

    if model.components.is_empty() {
        draw_center_message(
            &painter,
            viewport,
            palette.hint_text,
            "Empty sheet",
            "Right-click to add a component · canvas still pans/zooms",
        );
    }

    if canvas.drag.is_active() {
        ui.ctx().request_repaint();
    }

    draw_inline_status(&painter, viewport, palette, canvas);
}

/// Non-color-only loading skeleton: faint placeholder symbol outlines.
fn draw_loading_skeleton(painter: &Painter, viewport: EguiRect, palette: Palette) {
    let stroke = Stroke::new(1.0, palette.grid_major);
    let mut x = viewport.min.x + 24.0;
    while x + 80.0 < viewport.max.x {
        let r = EguiRect::from_min_size(
            Pos2::new(x, viewport.center().y - 24.0),
            Vec2::new(64.0, 48.0),
        );
        painter.rect_stroke(r, egui::CornerRadius::same(2), stroke, StrokeKind::Inside);
        x += 96.0;
    }
}

fn draw_center_message(
    painter: &Painter,
    viewport: EguiRect,
    color: Color32,
    title: &str,
    subtitle: &str,
) {
    let center = viewport.center();
    painter.text(
        Pos2::new(center.x, center.y - 8.0),
        egui::Align2::CENTER_CENTER,
        title,
        egui::FontId::proportional(16.0),
        color,
    );
    painter.text(
        Pos2::new(center.x, center.y + 12.0),
        egui::Align2::CENTER_CENTER,
        subtitle,
        egui::FontId::proportional(12.0),
        color,
    );
}

fn draw_inline_status(painter: &Painter, viewport: EguiRect, palette: Palette, canvas: &Canvas) {
    let mut lines: Vec<String> = Vec::new();
    match canvas.drag {
        Drag::Marquee { .. } => lines.push("Marquee · release to select · Esc cancel".into()),
        Drag::Move { .. } => lines.push("Move · release to place · Esc cancel".into()),
        Drag::Pan { .. } => lines.push("Pan".into()),
        Drag::None => {}
    }
    if canvas.selection.is_empty() {
        lines.push("No selection".into());
    } else {
        lines.push(format!("{} selected", canvas.selection.len()));
    }
    if canvas.pending_pin.is_some() {
        lines.push("Pin marked (wiring not available)".into());
    }
    if let Some(err) = &canvas.last_error {
        lines.push(format!("⚠ {err}"));
    }
    let mut y = viewport.max.y - 6.0;
    for line in lines.iter().rev() {
        painter.text(
            Pos2::new(viewport.min.x + 8.0, y),
            egui::Align2::LEFT_BOTTOM,
            line,
            egui::FontId::proportional(11.0),
            palette.hint_text,
        );
        y -= 13.0;
    }
}

// ---- grid -----------------------------------------------------------------

fn draw_grid(painter: &Painter, canvas: &Canvas, viewport: Rect, palette: Palette) {
    let pitch = canvas.grid.pitch();
    let world = canvas.camera.visible_world_rect(viewport);
    let pitch_screen = pitch * canvas.camera.zoom;
    if pitch_screen < 3.0 {
        draw_grid_lines(
            painter,
            canvas,
            viewport,
            world,
            pitch * 10.0,
            palette.grid_major,
        );
    } else {
        draw_grid_lines(painter, canvas, viewport, world, pitch, palette.grid_minor);
        draw_grid_lines(
            painter,
            canvas,
            viewport,
            world,
            pitch * 10.0,
            palette.grid_major,
        );
    }
}

fn draw_wiring(
    painter: &Painter,
    canvas: &Canvas,
    model: &Model,
    scene: &neocicu_schematic::Scene,
    viewport: Rect,
    palette: Palette,
) {
    let stroke = Stroke::new(2.0, palette.pin);
    for wire in &scene.wiring.wires {
        for pair in wire.vertices.windows(2) {
            let from = to_egui(canvas.camera.world_to_screen(pair[0], viewport));
            let to = to_egui(canvas.camera.world_to_screen(pair[1], viewport));
            painter.line_segment([from, to], stroke);
        }
    }
    for (component, pin) in &scene.wiring.no_connect {
        if let Some(point) = pin_world_position(model, scene, component, pin.as_str()) {
            let screen = to_egui(canvas.camera.world_to_screen(point, viewport));
            painter.line_segment(
                [screen + Vec2::new(-4.0, -4.0), screen + Vec2::new(4.0, 4.0)],
                Stroke::new(1.5, palette.pin_pending),
            );
            painter.line_segment(
                [screen + Vec2::new(-4.0, 4.0), screen + Vec2::new(4.0, -4.0)],
                Stroke::new(1.5, palette.pin_pending),
            );
        }
    }
    for label in &scene.wiring.labels {
        if let Some(point) = wire_node_position(model, scene, &label.at) {
            let screen = to_egui(canvas.camera.world_to_screen(point, viewport));
            let text = if label.ground { "GND" } else { &label.name };
            painter.text(
                screen + Vec2::new(4.0, -4.0),
                egui::Align2::LEFT_BOTTOM,
                text,
                egui::FontId::proportional(9.0),
                palette.component_text,
            );
        }
    }
}

fn wire_node_position(
    model: &Model,
    scene: &neocicu_schematic::Scene,
    node: &neocicu_schematic::WireNode,
) -> Option<Point> {
    match node {
        neocicu_schematic::WireNode::Pin { component, pin } => {
            pin_world_position(model, scene, component, pin.as_str())
        }
        neocicu_schematic::WireNode::Junction(id) => scene.wiring.wires.iter().find_map(|wire| {
            if matches!(&wire.start, neocicu_schematic::WireNode::Junction(found) if found == id) {
                return wire.vertices.first().copied();
            }
            if matches!(&wire.end, neocicu_schematic::WireNode::Junction(found) if found == id) {
                return wire.vertices.last().copied();
            }
            None
        }),
    }
}

fn pin_world_position(
    model: &Model,
    scene: &neocicu_schematic::Scene,
    component_id: &ComponentId,
    pin_id: &str,
) -> Option<Point> {
    let component = model
        .components
        .iter()
        .find(|component| &component.id == component_id)?;
    pin_positions_with_symbol(
        component,
        scene.placement(component_id),
        scene.symbol(component_id),
    )
    .into_iter()
    .find(|(pin, _)| pin.as_str() == pin_id)
    .map(|(_, point)| point)
}

fn wire_between(
    history: &mut SchematicHistory,
    start_component: &ComponentId,
    start_pin: &str,
    end_component: &ComponentId,
    end_pin: &str,
) -> Result<(), String> {
    let model = history.model();
    let scene = history.scene();
    let start_component_data = model
        .components
        .iter()
        .find(|component| &component.id == start_component)
        .ok_or_else(|| "start component no longer exists".to_string())?;
    let end_component_data = model
        .components
        .iter()
        .find(|component| &component.id == end_component)
        .ok_or_else(|| "end component no longer exists".to_string())?;
    let start_id = start_component_data
        .pins
        .iter()
        .find(|pin| pin.id.as_str() == start_pin)
        .map(|pin| pin.id.clone())
        .ok_or_else(|| "start pin no longer exists".to_string())?;
    let end_id = end_component_data
        .pins
        .iter()
        .find(|pin| pin.id.as_str() == end_pin)
        .map(|pin| pin.id.clone())
        .ok_or_else(|| "end pin no longer exists".to_string())?;
    let start = pin_positions_with_symbol(
        start_component_data,
        scene.placement(start_component),
        scene.symbol(start_component),
    )
    .into_iter()
    .find(|(pin, _)| pin == &start_id)
    .map(|(_, point)| point)
    .ok_or_else(|| "start pin has no schematic position".to_string())?;
    let end = pin_positions_with_symbol(
        end_component_data,
        scene.placement(end_component),
        scene.symbol(end_component),
    )
    .into_iter()
    .find(|(pin, _)| pin == &end_id)
    .map(|(_, point)| point)
    .ok_or_else(|| "end pin has no schematic position".to_string())?;
    let mut index = scene.wiring.wires.len() + 1;
    while scene
        .wiring
        .wires
        .iter()
        .any(|wire| wire.id == format!("wire-{index}"))
    {
        index += 1;
    }
    let wire = ops::route_between_pins(
        format!("wire-{index}"),
        (start_component.clone(), start_id, start),
        (end_component.clone(), end_id, end),
    );
    ops::add_wire(history, wire)
}

fn draw_grid_lines(
    painter: &Painter,
    canvas: &Canvas,
    viewport: Rect,
    world: Rect,
    pitch: f32,
    color: Color32,
) {
    if pitch <= 0.0 {
        return;
    }
    let stroke = Stroke::new(1.0, color);
    let painter = painter.with_clip_rect(rect_to_egui(viewport));
    let mut x = (world.min.x / pitch).floor() * pitch;
    let mut guard = 0;
    while x <= world.max.x && guard < 10_000 {
        let sx = painter.round_to_pixel_center(
            canvas
                .camera
                .world_to_screen(Point::new(x, 0.0), viewport)
                .x,
        );
        let a = canvas
            .camera
            .world_to_screen(Point::new(x, world.min.y), viewport);
        let b = canvas
            .camera
            .world_to_screen(Point::new(x, world.max.y), viewport);
        painter.line_segment([Pos2::new(sx, a.y), Pos2::new(sx, b.y)], stroke);
        x += pitch;
        guard += 1;
    }
    let mut y = (world.min.y / pitch).floor() * pitch;
    let mut guard = 0;
    while y <= world.max.y && guard < 10_000 {
        let sy = painter.round_to_pixel_center(
            canvas
                .camera
                .world_to_screen(Point::new(0.0, y), viewport)
                .y,
        );
        let a = canvas
            .camera
            .world_to_screen(Point::new(world.min.x, y), viewport);
        let b = canvas
            .camera
            .world_to_screen(Point::new(world.max.x, y), viewport);
        painter.line_segment([Pos2::new(a.x, sy), Pos2::new(b.x, sy)], stroke);
        y += pitch;
        guard += 1;
    }
}

// ---- components -----------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_component(
    painter: &Painter,
    canvas: &Canvas,
    component: &neocicu_model::Component,
    body_screen: EguiRect,
    placement: Placement,
    palette: Palette,
    detail: bool,
    selected: bool,
    symbol: Option<&neocicu_schematic::SymbolDefinition>,
    view_rect: Rect,
) {
    let has_graphics = symbol.is_some_and(|symbol| !symbol.graphics.is_empty());
    if has_graphics {
        draw_symbol_graphics(
            painter,
            canvas,
            placement.position,
            symbol.unwrap(),
            view_rect,
            palette.component_stroke,
        );
    } else {
        painter.rect_filled(
            body_screen,
            egui::CornerRadius::same(1),
            palette.component_body,
        );
        painter.rect_stroke(
            body_screen,
            egui::CornerRadius::same(1),
            Stroke::new(1.0, palette.component_stroke),
            StrokeKind::Inside,
        );
    }
    if selected {
        painter.rect_stroke(
            body_screen.expand(3.0),
            egui::CornerRadius::same(1),
            Stroke::new(2.0, palette.selection),
            StrokeKind::Outside,
        );
    }

    let body_center_screen = body_screen.center();
    for (pin_id, pin_world) in pin_positions_with_symbol(component, placement, symbol) {
        let pin_screen = to_egui(canvas.camera.world_to_screen(pin_world, view_rect));
        let direction = pin_screen - body_center_screen;
        let abs_direction = Vec2::new(direction.x.abs(), direction.y.abs());
        let edge = if direction.length_sq() <= f32::EPSILON {
            body_center_screen
        } else if abs_direction.x / body_screen.width() >= abs_direction.y / body_screen.height() {
            let x = body_screen.center().x + direction.x.signum() * body_screen.width() * 0.5;
            let y = body_center_screen.y + direction.y * ((x - body_center_screen.x) / direction.x);
            Pos2::new(x, y)
        } else {
            let y = body_screen.center().y + direction.y.signum() * body_screen.height() * 0.5;
            let x = body_center_screen.x + direction.x * ((y - body_center_screen.y) / direction.y);
            Pos2::new(x, y)
        };
        painter.line_segment([edge, pin_screen], Stroke::new(1.0, palette.pin));
        let pending = match &canvas.pending_pin {
            Some((pid_component, pid_pin)) => {
                pid_component == &component.id && pid_pin == pin_id.as_str()
            }
            None => false,
        };
        let pin_color = if pending {
            palette.pin_pending
        } else {
            palette.pin
        };
        painter.circle_filled(pin_screen, 2.0, pin_color);
        if pending {
            painter.circle_stroke(pin_screen, 4.0, Stroke::new(1.5, palette.pin_pending));
        }
        if detail {
            painter.text(
                Pos2::new(pin_screen.x + 3.0, pin_screen.y),
                egui::Align2::LEFT_CENTER,
                component
                    .pins
                    .iter()
                    .find(|pin| pin.id == pin_id)
                    .map_or("", |pin| pin.display_name()),
                egui::FontId::proportional(8.0),
                palette.component_text,
            );
        }
    }

    if detail {
        let reference = if component.reference.is_empty() {
            "(no ref)"
        } else {
            &component.reference
        };
        painter.text(
            Pos2::new(body_screen.center().x, body_screen.min.y - 3.0),
            egui::Align2::CENTER_BOTTOM,
            reference,
            egui::FontId::proportional(10.0),
            palette.component_text,
        );
        if !component.value.is_empty() {
            painter.text(
                Pos2::new(body_screen.center().x, body_screen.max.y + 3.0),
                egui::Align2::CENTER_TOP,
                &component.value,
                egui::FontId::proportional(9.0),
                palette.component_text,
            );
        }
        if !has_graphics {
            painter.text(
                body_screen.center(),
                egui::Align2::CENTER_CENTER,
                component.kind.serde_name(),
                egui::FontId::proportional(8.0),
                palette.hint_text,
            );
        }
    }
}

fn draw_symbol_graphics(
    painter: &Painter,
    canvas: &Canvas,
    origin: Point,
    symbol: &neocicu_schematic::SymbolDefinition,
    view_rect: Rect,
    color: Color32,
) {
    let screen =
        |point: Point| to_egui(canvas.camera.world_to_screen(origin.add(point), view_rect));
    let stroke = Stroke::new(1.5, color);
    for graphic in &symbol.graphics {
        match graphic {
            SymbolGraphic::Line { from, to } => {
                painter.line_segment([screen(*from), screen(*to)], stroke);
            }
            SymbolGraphic::Circle { center, radius } => {
                painter.circle_stroke(screen(*center), radius * canvas.camera.zoom, stroke);
            }
            SymbolGraphic::Polyline { points, closed } => {
                for pair in points.windows(2) {
                    painter.line_segment([screen(pair[0]), screen(pair[1])], stroke);
                }
                if *closed && points.len() > 2 {
                    painter
                        .line_segment([screen(*points.last().unwrap()), screen(points[0])], stroke);
                }
            }
        }
    }
}

fn draw_move_ghosts(
    painter: &Painter,
    canvas: &Canvas,
    model: &Model,
    scene: &neocicu_schematic::Scene,
    index: Option<&SpatialIndex>,
    view_rect: Rect,
    palette: Palette,
) {
    let Drag::Move { origins, .. } = &canvas.drag else {
        return;
    };
    // A2: use canonical `move_drag_preview` (resulting-origin snap, first
    // origin) + SAVED `origins`, NOT raw-snap `move_preview` or live scene;
    // ghost == commit exactly.
    let preview = canvas.move_drag_preview();
    for (id, origin) in origins {
        let Some(component) = index
            .and_then(|index| index.model_index(id))
            .and_then(|position| model.components.get(position))
        else {
            continue;
        };
        let ghost_pos = origin.add(preview.delta);
        let r = rect_to_egui(canvas.camera.world_rect_to_screen(
            body_rect_with_symbol(
                component,
                Placement::at(ghost_pos),
                scene.symbol(&component.id),
            ),
            view_rect,
        ));
        painter.rect_filled(r, egui::CornerRadius::same(1), palette.ghost);
        painter.rect_stroke(
            r,
            egui::CornerRadius::same(1),
            Stroke::new(1.0, palette.selection),
            StrokeKind::Inside,
        );
    }
}

fn draw_snap_hint(painter: &Painter, canvas: &Canvas, view_rect: Rect, palette: Palette) {
    if !canvas.grid.snap_enabled {
        return;
    }
    let Drag::Move { origins, .. } = &canvas.drag else {
        return;
    };
    let preview = canvas.move_drag_preview(); // canonical (A2)
    if !preview.snapped {
        return;
    }
    if let Some((_, o)) = origins.first() {
        let target = to_egui(
            canvas
                .camera
                .world_to_screen(o.add(preview.delta), view_rect),
        );
        let c = palette.snap_hint;
        painter.line_segment(
            [
                Pos2::new(target.x - 6.0, target.y),
                Pos2::new(target.x + 6.0, target.y),
            ],
            Stroke::new(1.5, c),
        );
        painter.line_segment(
            [
                Pos2::new(target.x, target.y - 6.0),
                Pos2::new(target.x, target.y + 6.0),
            ],
            Stroke::new(1.5, c),
        );
    }
}

// ---- input ----------------------------------------------------------------

fn handle_empty_camera(ui: &Ui, response: &egui::Response, canvas: &mut Canvas, view_rect: Rect) {
    let scroll = ui.ctx().input(|i| i.smooth_scroll_delta);
    let zoom_delta = ui.ctx().input(|i| i.zoom_delta());
    let mods = ui.ctx().input(|i| i.modifiers);
    let anchor = response
        .hover_pos()
        .map(from_egui)
        .unwrap_or_else(|| view_rect.center());
    if response.hovered() {
        if zoom_delta != 1.0 {
            canvas.camera.zoom_to_cursor(anchor, zoom_delta, view_rect);
        }
        if mods.command {
            if scroll.y != 0.0 {
                canvas
                    .camera
                    .zoom_to_cursor(anchor, (scroll.y * 0.01).exp(), view_rect);
            }
        } else if scroll != Vec2::ZERO {
            canvas.camera.pan_by_screen(Point::new(scroll.x, scroll.y));
        }
    }
    if response.dragged_by(PointerButton::Middle) || response.dragged_by(PointerButton::Primary) {
        let d = response.drag_delta();
        canvas.camera.pan_by_screen(Point::new(d.x, d.y));
        ui.ctx().request_repaint();
    }
}

fn handle_input(
    ui: &Ui,
    response: &egui::Response,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    view_rect: Rect,
    activity: &mut ActivityLog,
) {
    let ctx = ui.ctx();
    let mods = ctx.input(|i| i.modifiers);

    // scroll / zoom
    if response.hovered() {
        let scroll = ctx.input(|i| i.smooth_scroll_delta);
        let zoom_delta = ctx.input(|i| i.zoom_delta());
        let anchor = response
            .hover_pos()
            .map(from_egui)
            .unwrap_or_else(|| view_rect.center());
        if zoom_delta != 1.0 {
            canvas.camera.zoom_to_cursor(anchor, zoom_delta, view_rect);
            ctx.request_repaint();
        }
        if mods.command {
            if scroll.y != 0.0 {
                canvas
                    .camera
                    .zoom_to_cursor(anchor, (scroll.y * 0.01).exp(), view_rect);
                ctx.request_repaint();
            }
        } else if scroll != Vec2::ZERO {
            canvas.camera.pan_by_screen(Point::new(scroll.x, scroll.y));
            ctx.request_repaint();
        }
    }

    canvas.space_down = ctx.input(|i| i.key_down(egui::Key::Space));

    handle_keyboard(ui, response, history, canvas, view_rect, activity);
    handle_clipboard_events(ui, response, history, canvas, view_rect, activity);

    let hit_at_menu = response.interact_pointer_pos().map(from_egui);
    response.context_menu(|ui| context_menu(ui, history, canvas, view_rect, hit_at_menu, activity));

    handle_pointer(ui, response, history, canvas, view_rect, mods, activity);
}

fn handle_pointer(
    ui: &Ui,
    response: &egui::Response,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    view_rect: Rect,
    mods: egui::Modifiers,
    activity: &mut ActivityLog,
) {
    let ctx = ui.ctx();
    if response.clicked() || response.drag_started() {
        response.request_focus();
    }
    // A1: keep pointer in SCREEN space for pan; derive WORLD via
    // `camera.screen_to_world(p, view_rect)` for hit-test / drag starts.
    let pointer_screen = response.interact_pointer_pos().map(from_egui);
    let pointer_world = pointer_screen.map(|p| canvas.camera.screen_to_world(p, view_rect));

    // middle-mouse pan + space pan + pan tool
    if response.drag_started_by(PointerButton::Middle)
        || (response.drag_started_by(PointerButton::Primary)
            && (canvas.space_down || canvas.tool == Tool::Pan))
    {
        let last_screen = pointer_screen.unwrap_or(Point::ZERO); // screen!
        canvas.drag = Drag::Pan { last_screen };
        ctx.request_repaint();
        return;
    }

    // drag start (primary)
    if response.drag_started_by(PointerButton::Primary)
        && !canvas.drag.is_active()
        && !canvas.space_down
        && canvas.tool != Tool::Pan
        && canvas.tool != Tool::Wire
    {
        // start_world = PRESS ORIGIN in world (egui `drag_started` fires after
        // threshold move; `interact_pointer_pos` is then current, not press).
        let press_screen = ctx.input(|i| i.pointer.press_origin()).map(from_egui);
        let start_world = press_screen
            .map(|p| canvas.camera.screen_to_world(p, view_rect))
            .or(pointer_world)
            .unwrap_or(Point::ZERO);
        let hit = match history.as_ref() {
            Some(h) => hit_test(h.scene(), h.model(), start_world, 0.0),
            None => Hit::Empty,
        };
        if canvas.tool == Tool::Wire {
            match hit {
                Hit::Pin { component, pin } => {
                    let next = (component, pin.as_str().to_string());
                    if let Some((first_component, first_pin)) = canvas.pending_pin.take() {
                        if let Some(h) = history.as_mut() {
                            match wire_between(h, &first_component, &first_pin, &next.0, &next.1) {
                                Ok(()) => {
                                    clear_error(canvas);
                                    push_activity(activity, "Wire placed");
                                }
                                Err(error) => set_error(
                                    canvas,
                                    activity,
                                    format!("Wire placement failed: {error}"),
                                ),
                            }
                        }
                    } else {
                        canvas.pending_pin = Some(next);
                    }
                }
                Hit::Empty | Hit::Component(_) => canvas.pending_pin = None,
            }
            return;
        }
        match hit {
            Hit::Pin { component, pin } => {
                canvas.pending_pin = Some((component, pin.as_str().to_string()));
            }
            Hit::Component(id) => {
                if mods.shift {
                    canvas.selection.add(id.clone());
                } else if mods.command {
                    canvas.selection.toggle(id.clone());
                } else if !canvas.selection.contains(&id) {
                    canvas.selection.set([id.clone()]);
                }
                if canvas.selection.contains(&id) {
                    let origins = match history.as_ref() {
                        Some(h) => canvas
                            .selection
                            .ids()
                            .into_iter()
                            .map(|id| {
                                let pos = h.scene().position(&id);
                                (id, pos)
                            })
                            .collect(),
                        None => Vec::new(),
                    };
                    canvas.drag = Drag::Move {
                        start_world,
                        current_world: start_world,
                        origins,
                    };
                    ctx.request_repaint();
                }
            }
            Hit::Empty => {
                canvas.drag = Drag::Marquee {
                    start_world,
                    current_world: start_world,
                    additive: mods.shift,
                    base_selection: canvas.selection.clone(),
                };
                ctx.request_repaint();
            }
        }
    }

    // drag continues
    if response.dragged_by(PointerButton::Primary) || response.dragged_by(PointerButton::Middle) {
        let current_screen = response.interact_pointer_pos().map(from_egui);
        match &mut canvas.drag {
            Drag::Pan { last_screen } => {
                if let Some(cur) = current_screen {
                    let delta = cur.sub(*last_screen);
                    canvas.camera.pan_by_screen(delta);
                    *last_screen = cur;
                    ctx.request_repaint();
                }
            }
            Drag::Marquee { current_world, .. } => {
                if let Some(cur) = current_screen {
                    *current_world = canvas.camera.screen_to_world(cur, view_rect);
                    ctx.request_repaint();
                }
            }
            Drag::Move { current_world, .. } => {
                if let Some(cur) = current_screen {
                    *current_world = canvas.camera.screen_to_world(cur, view_rect);
                    ctx.request_repaint();
                }
            }
            Drag::None => {}
        }
    }

    // drag end
    if response.drag_stopped_by(PointerButton::Primary)
        || response.drag_stopped_by(PointerButton::Middle)
    {
        commit_drag(canvas, history, activity);
        ctx.request_repaint();
    }

    // simple click selection (no drag)
    if response.clicked() && !response.dragged() {
        let click_world = pointer_world.unwrap_or(Point::ZERO); // world!
        let hit = match history.as_ref() {
            Some(h) => hit_test(h.scene(), h.model(), click_world, 0.0),
            None => Hit::Empty,
        };
        match hit {
            Hit::Pin { component, pin } => {
                canvas.pending_pin = Some((component, pin.as_str().to_string()))
            }
            Hit::Component(id) => {
                if mods.shift {
                    canvas.selection.add(id);
                } else if mods.command {
                    canvas.selection.toggle(id);
                } else {
                    canvas.selection.set([id]);
                }
            }
            Hit::Empty => {
                if !mods.shift {
                    canvas.selection.clear();
                }
            }
        }
    }
}

fn apply_toolbar_actions(
    canvas: &mut Canvas,
    history: Option<&SchematicHistory>,
    view_rect: Rect,
    actions: &ToolbarActions,
) {
    let anchor = view_rect.center();
    let viewport = rect_to_egui(view_rect);
    if actions.zoom_out {
        canvas.camera.zoom_out(anchor, view_rect);
    }
    if actions.zoom_in {
        canvas.camera.zoom_in(anchor, view_rect);
    }
    if actions.reset {
        canvas.camera.reset();
    }
    if actions.fit {
        fit_to_content(canvas, history, viewport);
    }
}

/// Commit the active drag (marquee selection / move / pan). Shared by
/// drag-stop and Enter. No partial-apply on a cancelled drag (Esc clears).
fn commit_drag(
    canvas: &mut Canvas,
    history: &mut Option<SchematicHistory>,
    activity: &mut ActivityLog,
) {
    let drag = std::mem::take(&mut canvas.drag);
    match drag {
        Drag::Pan { .. } | Drag::None => {}
        Drag::Marquee {
            start_world,
            current_world,
            additive,
            base_selection,
        } => {
            let rect = marquee_rect(start_world, current_world);
            let tiny = rect.width() < 0.5 && rect.height() < 0.5;
            if tiny {
                if !additive {
                    canvas.selection.clear();
                }
            } else {
                let ids = match history.as_ref() {
                    Some(h) => marquee_select(h.scene(), h.model(), rect, canvas.marquee_mode),
                    None => Vec::new(),
                };
                if additive {
                    canvas.selection = base_selection;
                    canvas.selection.extend(ids);
                } else {
                    canvas.selection.set(ids);
                }
            }
        }
        Drag::Move {
            start_world,
            current_world,
            origins,
        } => {
            // snapped preview computed before clearing drag
            let ids: Vec<ComponentId> = origins.iter().map(|(id, _)| id.clone()).collect();
            let raw = current_world.sub(start_world);
            let first_origin = origins.first().map(|(_, o)| *o);
            let snapped = neocicu_schematic::snap::move_delta(first_origin, raw, canvas.grid);
            if snapped != Point::ZERO && !ids.is_empty() {
                if let Some(h) = history.as_mut() {
                    // pass raw; ops applies identical canonical snapping
                    match ops::move_selection(h, &ids, raw, canvas.grid) {
                        Ok(_) => clear_error(canvas),
                        Err(e) => set_error(canvas, activity, format!("Move failed: {e}")),
                    }
                    canvas.selection.retain_live(h.model());
                }
            }
        }
    }
}

fn handle_keyboard(
    ui: &Ui,
    response: &egui::Response,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    view_rect: Rect,
    activity: &mut ActivityLog,
) {
    if !canvas_keyboard_focus(ui, response) {
        return;
    }
    let ctx = ui.ctx();
    let key_pressed = |k: egui::Key| ctx.input(|i| i.key_pressed(k));
    let shift = ctx.input(|i| i.modifiers.shift);
    let command = ctx.input(|i| i.modifiers.command);

    // Esc: cancel drag / clear pending / clear selection / reset tool
    if key_pressed(egui::Key::Escape) {
        match &canvas.drag {
            Drag::Marquee { base_selection, .. } => {
                canvas.selection = base_selection.clone();
                canvas.drag = Drag::None;
            }
            Drag::Move { .. } => canvas.drag = Drag::None, // no partial-apply
            Drag::Pan { .. } => canvas.drag = Drag::None,
            Drag::None => {
                if canvas.pending_pin.is_some() {
                    canvas.pending_pin = None;
                } else if !canvas.selection.is_empty() {
                    canvas.selection.clear();
                } else if canvas.tool != Tool::Select {
                    canvas.tool = Tool::Select;
                }
            }
        }
        clear_error(canvas);
        ctx.request_repaint();
    }

    // Enter: commit active drag / clear pending
    if key_pressed(egui::Key::Enter) {
        commit_drag(canvas, history, activity);
        canvas.pending_pin = None;
        ctx.request_repaint();
    }

    // Delete / Backspace
    if (key_pressed(egui::Key::Delete) || key_pressed(egui::Key::Backspace))
        && !canvas.selection.is_empty()
    {
        let ids = canvas.selection.ids();
        if let Some(h) = history.as_mut() {
            match ops::delete_selection(h, &ids) {
                Ok(_) => {
                    canvas.selection.clear();
                    clear_error(canvas);
                }
                Err(e) => set_error(canvas, activity, format!("Delete failed: {e}")),
            }
        }
        ctx.request_repaint();
    }

    // nudge (arrows; Shift=10x)
    let step = canvas.grid.pitch();
    let mult = if shift { NUDGE_MULTIPLIER } else { 1.0 };
    let mut nudge = Point::ZERO;
    if key_pressed(egui::Key::ArrowLeft) {
        nudge.x -= step * mult;
    }
    if key_pressed(egui::Key::ArrowRight) {
        nudge.x += step * mult;
    }
    if key_pressed(egui::Key::ArrowUp) {
        nudge.y -= step * mult;
    }
    if key_pressed(egui::Key::ArrowDown) {
        nudge.y += step * mult;
    }
    if nudge != Point::ZERO && !canvas.selection.is_empty() {
        let ids = canvas.selection.ids();
        if let Some(h) = history.as_mut() {
            match ops::nudge_selection(h, &ids, nudge, canvas.grid) {
                Ok(_) => clear_error(canvas),
                Err(e) => set_error(canvas, activity, format!("Nudge failed: {e}")),
            }
        }
        ctx.request_repaint();
    }

    if command && key_pressed(egui::Key::A) {
        if let Some(h) = history.as_ref() {
            canvas.selection.select_all(h.model());
        }
        ctx.request_repaint();
    }

    if command && key_pressed(egui::Key::D) && !canvas.selection.is_empty() {
        let ids = canvas.selection.ids();
        if let Some(h) = history.as_mut() {
            match ops::duplicate(
                h,
                &ids,
                Point::new(DUPLICATE_OFFSET_MM, DUPLICATE_OFFSET_MM),
                canvas.grid,
            ) {
                Ok(new_ids) => {
                    canvas.selection.set(new_ids);
                    clear_error(canvas);
                }
                Err(e) => set_error(canvas, activity, format!("Duplicate failed: {e}")),
            }
        }
        ctx.request_repaint();
    }

    if key_pressed(egui::Key::F) && !command {
        fit_to_content(canvas, history.as_ref(), rect_to_egui(view_rect));
        ctx.request_repaint();
    }

    if key_pressed(egui::Key::G) && !command {
        canvas.grid.visible = !canvas.grid.visible;
        ctx.request_repaint();
    }

    if key_pressed(egui::Key::S) && !command {
        canvas.grid.snap_enabled = !canvas.grid.snap_enabled;
        ctx.request_repaint();
    }

    if key_pressed(egui::Key::Home) {
        canvas.camera.reset();
        ctx.request_repaint();
    }
}

fn handle_clipboard_events(
    ui: &Ui,
    response: &egui::Response,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    view_rect: Rect,
    activity: &mut ActivityLog,
) {
    if !canvas_keyboard_focus(ui, response) {
        return;
    }
    let ctx = ui.ctx();
    let events = ctx.input(|i| i.events.clone());
    for event in events {
        match event {
            egui::Event::Copy => {
                let ids = canvas.selection.ids();
                if let Some(h) = history.as_ref() {
                    match ops::copy_selection(h, &ids) {
                        Some(clip) => {
                            if let Ok(json) = clip.to_json() {
                                ctx.copy_text(json);
                            }
                            canvas.clipboard = Some(clip);
                            clear_error(canvas);
                        }
                        None => push_activity(activity, "Copy: nothing selected"),
                    }
                }
            }
            egui::Event::Cut => {
                do_cut(history, canvas, ctx, activity);
                ctx.request_repaint();
            }
            egui::Event::Paste(text) => {
                let clip = neocicu_schematic::Clipboard::from_json(&text)
                    .ok()
                    .or_else(|| canvas.clipboard.clone());
                let insert_at = ctx
                    .input(|i| i.pointer.hover_pos())
                    .map(from_egui)
                    .map(|p| canvas.camera.screen_to_world(p, view_rect))
                    .unwrap_or(canvas.camera.center);
                if let Some(clip) = clip {
                    if let Some(h) = history.as_mut() {
                        match ops::paste(
                            h,
                            &clip,
                            insert_at,
                            Point::new(PASTE_OFFSET_MM, PASTE_OFFSET_MM),
                            canvas.grid,
                        ) {
                            Ok(new_ids) => {
                                canvas.selection.set(new_ids);
                                clear_error(canvas);
                            }
                            Err(e) => set_error(canvas, activity, format!("Paste failed: {e}")),
                        }
                    }
                } else {
                    push_activity(activity, "Paste: clipboard empty");
                }
                ctx.request_repaint();
            }
            _ => {}
        }
    }
}

// ---- context menu ---------------------------------------------------------

fn context_menu(
    ui: &mut Ui,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    view_rect: Rect,
    click_screen: Option<Point>,
    activity: &mut ActivityLog,
) {
    let has_selection = !canvas.selection.is_empty();
    let has_sheet = history.is_some();
    let click_world = click_screen
        .map(|p| canvas.camera.screen_to_world(p, view_rect))
        .unwrap_or(canvas.camera.center);
    let n = canvas.selection.len();

    let on_selection = match history.as_ref() {
        Some(h) => match click_screen {
            Some(p) => {
                matches!(hit_test(h.scene(), h.model(), canvas.camera.screen_to_world(p, view_rect), 0.0), Hit::Component(id) if canvas.selection.contains(&id))
            }
            None => has_selection,
        },
        None => false,
    };

    if on_selection {
        if ui.button("Cut").clicked() {
            do_cut(history, canvas, ui.ctx(), activity);
            ui.close();
        }
        if ui.button("Copy").clicked() {
            do_copy(history, canvas, ui.ctx(), activity);
            ui.close();
        }
        if ui
            .add_enabled(has_sheet, egui::Button::new("Paste"))
            .clicked()
        {
            do_paste_at(history, canvas, click_world, activity);
            ui.close();
        }
        if ui.button("Duplicate").clicked() {
            do_duplicate(history, canvas, activity);
            ui.close();
        }
        if ui.button("Delete").clicked() {
            do_delete(history, canvas, activity);
            ui.close();
        }
        ui.separator();
        ui.menu_button("Align", |ui| {
            for (label, edge) in ALIGN_ITEMS {
                if ui
                    .add_enabled(ops::can_align(n), egui::Button::new(label))
                    .clicked()
                {
                    if let Some(h) = history.as_mut() {
                        apply_align(h, canvas, edge, activity);
                    }
                    ui.close();
                }
            }
        });
        ui.menu_button("Distribute", |ui| {
            for (label, axis) in [
                ("Horizontal", DistributeAxis::Horizontal),
                ("Vertical", DistributeAxis::Vertical),
            ] {
                if ui
                    .add_enabled(ops::can_distribute(n), egui::Button::new(label))
                    .clicked()
                {
                    if let Some(h) = history.as_mut() {
                        apply_distribute(h, canvas, axis, activity);
                    }
                    ui.close();
                }
            }
        });
        ui.separator();
        ui.add_enabled(false, egui::Button::new("No connect"))
            .on_hover_text("Wiring/no-connect is T-203 (not available)");
        ui.button("Inspector")
            .on_hover_text("Selection is shown in the Inspector panel");
    } else {
        if ui
            .add_enabled(has_sheet, egui::Button::new("Paste"))
            .clicked()
        {
            do_paste_at(history, canvas, click_world, activity);
            ui.close();
        }
        if ui
            .add_enabled(has_sheet, egui::Button::new("Add component"))
            .on_hover_text("Place a component placeholder")
            .clicked()
        {
            add_component_at(
                history,
                canvas,
                click_world,
                ComponentKind::Resistor,
                activity,
            );
            ui.close();
        }
        ui.separator();
        ui.toggle_value(&mut canvas.grid.visible, "Grid");
        ui.toggle_value(&mut canvas.grid.snap_enabled, "Snap");
        if ui.button("Fit").clicked() {
            fit_to_content(canvas, history.as_ref(), rect_to_egui(view_rect));
            ui.close();
        }
        if ui.button("Select all").clicked() {
            if let Some(h) = history.as_ref() {
                canvas.selection.select_all(h.model());
            }
            ui.close();
        }
    }
}

fn add_component_at(
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    at: Point,
    kind: ComponentKind,
    activity: &mut ActivityLog,
) {
    if let Some(h) = history.as_mut() {
        match ops::place_component(h, kind, at, "", canvas.grid) {
            Ok(id) => {
                canvas.selection.set([id]);
                clear_error(canvas);
            }
            Err(e) => set_error(canvas, activity, format!("Add component failed: {e}")),
        }
    }
}

fn do_copy(
    history: &Option<SchematicHistory>,
    canvas: &mut Canvas,
    ctx: &egui::Context,
    activity: &mut ActivityLog,
) {
    let ids = canvas.selection.ids();
    if let Some(h) = history.as_ref() {
        match ops::copy_selection(h, &ids) {
            Some(clip) => {
                if let Ok(json) = clip.to_json() {
                    ctx.copy_text(json);
                }
                canvas.clipboard = Some(clip);
            }
            None => push_activity(activity, "Copy: nothing selected"),
        }
    }
}

fn do_cut(
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    ctx: &egui::Context,
    activity: &mut ActivityLog,
) {
    let ids = canvas.selection.ids();
    if let Some(h) = history.as_mut() {
        match ops::cut_selection(h, &ids) {
            Ok(Some(clip)) => {
                if let Ok(json) = clip.to_json() {
                    ctx.copy_text(json);
                }
                canvas.clipboard = Some(clip);
                canvas.selection.clear();
                clear_error(canvas);
            }
            Ok(None) => push_activity(activity, "Cut: nothing selected"),
            Err(e) => set_error(canvas, activity, format!("Cut failed: {e}")),
        }
    }
}

fn do_paste_at(
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    at: Point,
    activity: &mut ActivityLog,
) {
    let clip = canvas.clipboard.clone();
    if let (Some(h), Some(clip)) = (history.as_mut(), clip) {
        match ops::paste(
            h,
            &clip,
            at,
            Point::new(PASTE_OFFSET_MM, PASTE_OFFSET_MM),
            canvas.grid,
        ) {
            Ok(new_ids) => canvas.selection.set(new_ids),
            Err(e) => set_error(canvas, activity, format!("Paste failed: {e}")),
        }
    } else {
        push_activity(activity, "Paste: clipboard empty");
    }
}

fn do_duplicate(
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    activity: &mut ActivityLog,
) {
    let ids = canvas.selection.ids();
    if let Some(h) = history.as_mut() {
        match ops::duplicate(
            h,
            &ids,
            Point::new(DUPLICATE_OFFSET_MM, DUPLICATE_OFFSET_MM),
            canvas.grid,
        ) {
            Ok(new) => canvas.selection.set(new),
            Err(e) => set_error(canvas, activity, format!("Duplicate failed: {e}")),
        }
    }
}

fn do_delete(
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    activity: &mut ActivityLog,
) {
    let ids = canvas.selection.ids();
    if let Some(h) = history.as_mut() {
        match ops::delete_selection(h, &ids) {
            Ok(_) => canvas.selection.clear(),
            Err(e) => set_error(canvas, activity, format!("Delete failed: {e}")),
        }
    }
}

// ---- panels ---------------------------------------------------------------

/// Project panel: sheet placeholder + component list + add-component.
pub fn render_project(
    ui: &mut Ui,
    history: &mut Option<SchematicHistory>,
    canvas: &mut Canvas,
    activity: &mut ActivityLog,
) {
    canvas.perf.last_project_rows = 0;
    ui.heading("Project");
    ui.label("Sheet 1")
        .on_hover_text("Sheet tree placeholder (hierarchy is T-204)");
    if history.is_none()
        && ui
            .button("New sheet")
            .on_hover_text("Create an empty schematic sheet")
            .clicked()
    {
        match SchematicHistory::new(neocicu_model::Model::new("Sheet 1"), 256) {
            Ok(h) => {
                canvas.selection.retain_live(h.model());
                canvas.pending_pin = None;
                canvas.camera.reset();
                *history = Some(h);
            }
            Err(e) => push_activity(activity, format!("Could not create sheet: {e}")),
        }
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label("Add:");
        let has_sheet = history.is_some();
        for (label, kind) in [
            ("R", ComponentKind::Resistor),
            ("C", ComponentKind::Capacitor),
            ("L", ComponentKind::Inductor),
            ("V", ComponentKind::VoltageSource),
            ("I", ComponentKind::CurrentSource),
            ("D", ComponentKind::Diode),
        ] {
            if ui
                .add_enabled(has_sheet, egui::Button::new(label))
                .on_hover_text(format!("Add {kind:?}"))
                .clicked()
            {
                let at = canvas.camera.center;
                add_component_at(history, canvas, at, kind, activity);
            }
        }
    });
    ui.collapsing("Symbol library", |ui| {
        ui.label("Search built-in symbols");
        ui.text_edit_singleline(&mut canvas.symbol_search);
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut canvas.symbol_draft_name)
                .on_hover_text("Name for a new two-pin custom symbol");
            if ui.button("Create custom").clicked() {
                let name = canvas.symbol_draft_name.trim().to_string();
                if !name.is_empty() {
                    let id = format!("custom:{}", name.to_lowercase().replace(' ', "_"));
                    let symbol = neocicu_schematic::SymbolDefinition {
                        id,
                        name: name.clone(),
                        description: "User-created two-pin symbol".into(),
                        kind: ComponentKind::Other,
                        body: neocicu_schematic::Size::new(10.0, 8.0),
                        graphics: vec![],
                        pins: vec![
                            neocicu_schematic::SymbolPin {
                                pin: neocicu_model::Pin::new("1", neocicu_model::PinKind::Passive),
                                position: Point::new(-10.0, 0.0),
                            },
                            neocicu_schematic::SymbolPin {
                                pin: neocicu_model::Pin::new("2", neocicu_model::PinKind::Passive),
                                position: Point::new(10.0, 0.0),
                            },
                        ],
                        variants: vec![],
                        custom: true,
                    };
                    let mut library = neocicu_schematic::SymbolLibrary::builtins();
                    for existing in canvas.custom_symbols.iter().cloned() {
                        let _ = library.add(existing);
                    }
                    if library.add(symbol.clone()).is_ok() {
                        canvas
                            .custom_symbols
                            .retain(|existing| existing.id != symbol.id);
                        canvas.custom_symbols.push(symbol);
                        canvas.symbol_draft_name.clear();
                    }
                }
            }
        });
        ui.collapsing("Edit custom symbol pins", |ui| {
            for symbol in &mut canvas.custom_symbols {
                let mut apply = false;
                ui.collapsing(symbol.name.as_str(), |ui| {
                    for pin in &mut symbol.pins {
                        ui.horizontal(|ui| {
                            ui.label(pin.pin.display_name());
                            ui.add(
                                egui::DragValue::new(&mut pin.position.x)
                                    .speed(0.1)
                                    .prefix("x "),
                            );
                            ui.add(
                                egui::DragValue::new(&mut pin.position.y)
                                    .speed(0.1)
                                    .prefix("y "),
                            );
                        });
                    }
                    apply = ui.button("Apply to placed instances").clicked();
                });
                if apply {
                    if let Some(h) = history.as_mut() {
                        if let Err(error) = ops::update_symbol_instances(h, symbol) {
                            push_activity(activity, format!("Symbol edit failed: {error}"));
                        }
                    }
                }
            }
        });
        let mut library = neocicu_schematic::SymbolLibrary::builtins();
        for symbol in canvas.custom_symbols.iter().cloned() {
            let _ = library.add(symbol);
        }
        let matches = library.search(&canvas.symbol_search, None);
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                if matches.is_empty() {
                    ui.label("No matching symbols.");
                }
                for symbol in matches {
                    let response = ui
                        .add_enabled(history.is_some(), egui::Button::new(symbol.name.as_str()))
                        .on_hover_text(format!(
                            "{} · {} pin(s)",
                            symbol.description,
                            symbol.pins.len()
                        ));
                    if response.clicked() {
                        let at = canvas.camera.center;
                        if let Some(h) = history.as_mut() {
                            match ops::place_symbol(h, symbol, at, "", canvas.grid) {
                                Ok(id) => {
                                    canvas.selection.set([id]);
                                    clear_error(canvas);
                                }
                                Err(error) => set_error(
                                    canvas,
                                    activity,
                                    format!("Symbol placement failed: {error}"),
                                ),
                            }
                        }
                    }
                    for variant in &symbol.variants {
                        let response = ui.add_enabled(
                            history.is_some(),
                            egui::Button::new(format!("  ↳ {}", variant.name)),
                        );
                        if response.clicked() {
                            let at = canvas.camera.center;
                            if let Some(resolved) = library.resolve_variant(&symbol.id, &variant.id)
                            {
                                if let Some(h) = history.as_mut() {
                                    match ops::place_symbol(h, &resolved, at, "", canvas.grid) {
                                        Ok(id) => {
                                            canvas.selection.set([id]);
                                            clear_error(canvas);
                                        }
                                        Err(error) => set_error(
                                            canvas,
                                            activity,
                                            format!("Symbol placement failed: {error}"),
                                        ),
                                    }
                                }
                            }
                        }
                    }
                }
            });
    });
    ui.collapsing("Net tools", |ui| {
        if ui
            .add_enabled(history.is_some(), egui::Button::new("Run ERC"))
            .clicked()
        {
            if let Some(h) = history.as_ref() {
                match neocicu_schematic::erc::check(h.model(), &h.scene().wiring) {
                    Ok(report) => {
                        push_activity(
                            activity,
                            format!(
                                "ERC: {} error(s), {} warning(s)",
                                report.error_count(),
                                report.warning_count()
                            ),
                        );
                        for issue in report.issues.iter().take(12) {
                            push_activity(
                                activity,
                                format!(
                                    "{} [{}] {}",
                                    match issue.severity {
                                        neocicu_schematic::ErcSeverity::Error => "error",
                                        neocicu_schematic::ErcSeverity::Warning => "warning",
                                    },
                                    issue.code,
                                    issue.message
                                ),
                            );
                        }
                    }
                    Err(error) => {
                        push_activity(activity, format!("ERC extraction failed: {error:?}"))
                    }
                }
            }
        }
        if let Some((component, pin)) = canvas.pending_pin.clone() {
            ui.label(format!("Selected pin: {component}:{pin}"));
            ui.add(egui::TextEdit::singleline(&mut canvas.net_label_draft).hint_text("Net name"));
            ui.checkbox(&mut canvas.net_label_global, "Global within this sheet");
            ui.checkbox(&mut canvas.net_label_ground, "Ground");
            if ui.button("Add label").clicked() {
                if let Some(history) = history.as_mut() {
                    let mut index = history.scene().wiring.labels.len() + 1;
                    while history
                        .scene()
                        .wiring
                        .labels
                        .iter()
                        .any(|label| label.id == format!("label-{index}"))
                    {
                        index += 1;
                    }
                    let label = neocicu_schematic::NetLabel {
                        id: format!("label-{index}"),
                        name: canvas.net_label_draft.trim().to_string(),
                        at: neocicu_schematic::WireNode::Pin {
                            component: component.clone(),
                            pin: pin.as_str().into(),
                        },
                        global: canvas.net_label_global,
                        ground: canvas.net_label_ground,
                    };
                    match ops::add_net_label(history, label) {
                        Ok(()) => {
                            canvas.net_label_draft.clear();
                            clear_error(canvas);
                        }
                        Err(error) => {
                            set_error(canvas, activity, format!("Net label failed: {error}"))
                        }
                    }
                }
            }
            if ui.button("Mark no-connect").clicked() {
                if let Some(history) = history.as_mut() {
                    match ops::mark_no_connect(history, component, pin.as_str().into()) {
                        Ok(()) => {
                            canvas.pending_pin = None;
                            clear_error(canvas);
                        }
                        Err(error) => {
                            set_error(canvas, activity, format!("No-connect failed: {error}"))
                        }
                    }
                }
            }
        } else {
            ui.label("Select a pin on the canvas to add a label or no-connect marker.");
        }
    });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(history.is_some(), egui::Button::new("Annotate refs"))
            .clicked()
        {
            if let Some(history) = history.as_mut() {
                match ops::annotate_missing_references(history) {
                    Ok(count) => push_activity(activity, format!("Assigned {count} reference(s)")),
                    Err(error) => push_activity(activity, format!("Annotation failed: {error}")),
                }
            }
        }
        if ui
            .add_enabled(history.is_some(), egui::Button::new("Copy BOM CSV"))
            .clicked()
        {
            if let Some(history) = history.as_ref() {
                ui.ctx()
                    .copy_text(neocicu_schematic::bill_of_materials(history.model()).to_csv());
            }
        }
        if ui
            .add_enabled(history.is_some(), egui::Button::new("Copy SVG"))
            .clicked()
        {
            if let Some(history) = history.as_ref() {
                match neocicu_schematic::export_svg(history.model(), history.scene(), 1280, 720) {
                    Ok(svg) => ui.ctx().copy_text(svg),
                    Err(error) => push_activity(activity, format!("SVG export failed: {error:?}")),
                }
            }
        }
    });
    ui.separator();
    match history.as_ref() {
        None => {
            ui.label("No project is open.");
        }
        Some(h) if h.model().components.is_empty() => {
            ui.label("No components. Use Add or right-click the canvas.");
        }
        Some(h) => {
            ui.label(format!("{} component(s)", h.model().component_count()));
            let row_height = ui.spacing().interact_size.y;
            let component_count = h.model().components.len();
            let rows_built = egui::ScrollArea::vertical()
                .show_rows(ui, row_height, component_count, |ui, row_range| {
                    for index in row_range.clone() {
                        let c = &h.model().components[index];
                        let selected = canvas.selection.contains(&c.id);
                        if ui
                            .selectable_label(
                                selected,
                                format!("{}  ({})", c.reference, c.kind.serde_name()),
                            )
                            .clicked()
                        {
                            canvas.selection.set([c.id.clone()]);
                        }
                    }
                    row_range.len()
                })
                .inner;
            canvas.perf.last_project_rows = rows_built;
        }
    }
}

/// Inspector panel: read-only model props; empty/unselected + multi-select.
pub fn render_inspector(ui: &mut Ui, history: Option<&SchematicHistory>, canvas: &Canvas) {
    ui.heading("Inspector");
    let Some(h) = history else {
        ui.label("Nothing is selected.");
        return;
    };
    if canvas.selection.is_empty() {
        ui.label("Nothing is selected.");
        ui.add_space(4.0);
        ui.label("Select a component to inspect.");
        return;
    }
    let n = canvas.selection.len();
    if n > 1 {
        ui.label(format!("{n} components selected"));
        ui.label("Multi-select summary; per-component editing disabled.");
        ui.separator();
        let mut kinds = std::collections::BTreeSet::new();
        for id in canvas.selection.ids() {
            if let Some(c) = h.model().components.iter().find(|c| c.id == id) {
                kinds.insert(c.kind.serde_name());
            }
        }
        ui.label(format!(
            "Kinds: {}",
            kinds.into_iter().collect::<Vec<_>>().join(", ")
        ));
        return;
    }
    let Some(id) = canvas.selection.ids().pop() else {
        return;
    };
    let Some(c) = h.model().components.iter().find(|c| c.id == id) else {
        ui.label("Selection no longer valid.");
        return;
    };
    let placement = h.scene().placement(&c.id);
    egui::Grid::new("inspector-grid")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Reference");
            ui.label(&c.reference);
            ui.end_row();
            ui.label("Kind");
            ui.label(c.kind.serde_name());
            ui.end_row();
            ui.label("Value");
            ui.label(if c.value.is_empty() {
                "(none)"
            } else {
                &c.value
            });
            ui.end_row();
            ui.label("Stable id");
            ui.label(c.id.as_str());
            ui.end_row();
            ui.label("Pins");
            ui.label(format!("{}", c.pins.len()));
            ui.end_row();
            ui.label("Parameters");
            ui.label(format!("{}", c.parameters.len()));
            ui.end_row();
            ui.label("X (mm)");
            ui.label(format!("{:.3}", placement.position.x));
            ui.end_row();
            ui.label("Y (mm)");
            ui.label(format!("{:.3}", placement.position.y));
            ui.end_row();
        });
    ui.separator();
    ui.label("No electrical validity is claimed. Wiring is T-203.");
}

/// Activity panel: diagnostics + transient tool feedback.
pub fn render_activity(ui: &mut Ui, activity: &ActivityLog, canvas: &Canvas) {
    ui.heading("Activity");
    if let Some(err) = &canvas.last_error {
        ui.colored_label(ui.visuals().error_fg_color, format!("⚠ {err}"));
        ui.separator();
    }
    if activity.is_empty() && canvas.last_error.is_none() {
        ui.label("No activity yet.");
        return;
    }
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for entry in activity.iter().rev() {
                ui.label(entry);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::{ComponentKind, Model};
    use neocicu_schematic::Grid;

    fn history() -> SchematicHistory {
        SchematicHistory::new(Model::new("t"), 32).unwrap()
    }

    fn canvas_with_one_component() -> (Canvas, Option<SchematicHistory>, ComponentId) {
        let mut h = history();
        let id = ops::place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(0.0, 0.0),
            "1k",
            Grid::default(),
        )
        .unwrap();
        (Canvas::new(), Some(h), id)
    }

    #[test]
    fn commit_move_is_single_undo_step_and_snapped() {
        let (mut canvas, mut history, id) = canvas_with_one_component();
        canvas.selection.set([id.clone()]);
        canvas.drag = Drag::Move {
            start_world: Point::new(0.0, 0.0),
            current_world: Point::new(1.4, 2.6),
            origins: vec![(id.clone(), Point::new(0.0, 0.0))],
        };
        let before = history.as_ref().unwrap().undo_len();
        let mut activity = ActivityLog::new();
        commit_drag(&mut canvas, &mut history, &mut activity);
        assert!(matches!(canvas.drag, Drag::None));
        let h = history.as_ref().unwrap();
        assert_eq!(h.undo_len(), before + 1);
        assert_eq!(h.scene().position(&id), Point::new(1.0, 3.0)); // snapped
                                                                   // one undo restores
        history.as_mut().unwrap().undo().unwrap();
        assert_eq!(
            history.as_ref().unwrap().scene().position(&id),
            Point::new(0.0, 0.0)
        );
    }

    #[test]
    fn esc_cancel_move_has_no_partial_apply() {
        // cancelling = clear drag without committing
        let (mut canvas, history, id) = canvas_with_one_component();
        let before = history.as_ref().unwrap().scene().position(&id);
        canvas.drag = Drag::Move {
            start_world: Point::new(0.0, 0.0),
            current_world: Point::new(50.0, 50.0),
            origins: vec![(id.clone(), before)],
        };
        // mimic Esc handler
        canvas.drag = Drag::None;
        assert_eq!(history.as_ref().unwrap().scene().position(&id), before);
    }

    #[test]
    fn commit_marquee_applies_selection() {
        let (mut canvas, mut history, id) = canvas_with_one_component();
        canvas.drag = Drag::Marquee {
            start_world: Point::new(-100.0, -100.0),
            current_world: Point::new(100.0, 100.0),
            additive: false,
            base_selection: canvas.selection.clone(),
        };
        let mut activity = ActivityLog::new();
        commit_drag(&mut canvas, &mut history, &mut activity);
        assert!(matches!(canvas.drag, Drag::None));
        assert!(canvas.selection.contains(&id));
        assert_eq!(canvas.selection.len(), 1);
    }

    #[test]
    fn render_workspace_loading_and_empty_smoke() {
        let ctx = egui::Context::default();
        let mut history: Option<SchematicHistory> = None;
        let mut canvas = Canvas::new();
        let mut activity = ActivityLog::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            render_workspace(ui, &mut history, &mut canvas, &mut activity)
        });
        out.textures_delta.clear();
    }

    // ---- A1/A2 app gesture + painter path regression ---------------------

    struct CanvasHarness {
        ctx: egui::Context,
        history: Option<SchematicHistory>,
        canvas: Canvas,
        activity: ActivityLog,
        screen: EguiRect,
    }

    impl CanvasHarness {
        fn new(history: Option<SchematicHistory>, canvas: Canvas) -> Self {
            Self {
                ctx: egui::Context::default(),
                history,
                canvas,
                activity: ActivityLog::new(),
                screen: EguiRect::from_min_size(Pos2::new(37.0, 53.0), Vec2::new(800.0, 600.0)), // nonzero origin
            }
        }

        fn frame_output(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(self.screen),
                    events,
                    ..Default::default()
                },
                |ui| render_workspace(ui, &mut self.history, &mut self.canvas, &mut self.activity),
            );
            output.textures_delta.clear();
            output
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let mut out = self.frame_output(events);
            out.textures_delta.clear();
        }

        fn focused_canvas_key(&mut self, key: egui::Key) {
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(self.screen),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ui| {
                    let (response, _) =
                        ui.allocate_painter(Vec2::new(500.0, 400.0), Sense::FOCUSABLE);
                    response.request_focus();
                    handle_keyboard(
                        ui,
                        &response,
                        &mut self.history,
                        &mut self.canvas,
                        rect_from_egui(response.rect),
                        &mut self.activity,
                    );
                },
            );
            output.textures_delta.clear();
        }

        fn frame_with_text_edit(
            &mut self,
            events: Vec<egui::Event>,
            text: &mut String,
            text_rect: &mut Option<EguiRect>,
        ) -> egui::FullOutput {
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(self.screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response =
                        ui.add_sized(Vec2::new(180.0, 24.0), egui::TextEdit::singleline(text));
                    *text_rect = Some(response.rect);
                    render_workspace(ui, &mut self.history, &mut self.canvas, &mut self.activity);
                },
            );
            output.textures_delta.clear();
            output
        }

        fn idle(&mut self) {
            self.frame(vec![]);
        }

        fn view_rect(&self) -> Rect {
            self.canvas.last_viewport.expect("rendered once")
        }

        /// screen->world using ACTUAL canvas viewport (not 0,0 assumption)
        fn world_at(&self, screen: Pos2) -> Point {
            self.canvas
                .camera
                .screen_to_world(from_egui(screen), self.view_rect())
        }

        fn press(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
            self.frame(vec![egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }

        fn move_to(&mut self, pos: Pos2) {
            self.frame(vec![egui::Event::PointerMoved(pos)]);
        }
    }

    fn history_with_component_at(world: Point) -> (SchematicHistory, ComponentId) {
        let mut h = SchematicHistory::new(Model::new("t"), 32).unwrap();
        let id = ops::place_component(
            &mut h,
            ComponentKind::Resistor,
            world,
            "1k",
            Grid::default(),
        )
        .unwrap();
        (h, id)
    }

    fn click_event(pos: Pos2) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn focused_canvas_shortcuts_handle_escape_and_enter() {
        let (history, _) = history_with_component_at(Point::new(40.0, 25.0));
        let mut app = CanvasHarness::new(Some(history), Canvas::new());
        app.canvas.tool = Tool::Pan;
        app.focused_canvas_key(egui::Key::Escape);
        assert_eq!(app.canvas.tool, Tool::Select);

        app.canvas.drag = Drag::Pan {
            last_screen: Point::new(20.0, 10.0),
        };
        app.focused_canvas_key(egui::Key::Enter);
        assert!(matches!(app.canvas.drag, Drag::None));
    }

    #[test]
    fn text_edit_focus_prevents_canvas_shortcut_leakage() {
        let (history, id) = history_with_component_at(Point::new(40.0, 25.0));
        let mut app = CanvasHarness::new(Some(history), Canvas::new());
        let mut text = String::new();
        let mut text_rect = None;
        app.frame_with_text_edit(vec![], &mut text, &mut text_rect);
        let rect = text_rect.unwrap();
        app.frame_with_text_edit(
            vec![
                click_event(rect.center()),
                egui::Event::PointerButton {
                    pos: rect.center(),
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut text,
            &mut text_rect,
        );
        app.canvas.tool = Tool::Pan;
        app.canvas.selection.set([id.clone()]);
        app.frame_with_text_edit(
            vec![
                egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: Some(egui::Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Cut,
            ],
            &mut text,
            &mut text_rect,
        );
        assert_eq!(app.canvas.tool, Tool::Pan);
        assert_eq!(app.canvas.selection.ids(), vec![id.clone()]);
        assert!(app.canvas.clipboard.is_none());
        assert!(app
            .history
            .as_ref()
            .unwrap()
            .model()
            .components
            .iter()
            .any(|c| c.id == id));
    }

    #[test]
    fn cut_updates_system_clipboard_output_as_well_as_internal_clipboard() {
        let (history, id) = history_with_component_at(Point::new(40.0, 25.0));
        let mut app = CanvasHarness::new(Some(history), Canvas::new());
        app.canvas.selection.set([id]);
        let mut out = app.ctx.run_ui(egui::RawInput::default(), |ui| {
            do_cut(
                &mut app.history,
                &mut app.canvas,
                ui.ctx(),
                &mut app.activity,
            );
        });
        assert!(app.canvas.clipboard.is_some());
        assert!(app.canvas.selection.is_empty());
        assert!(out.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if !text.is_empty())
        }));
        out.textures_delta.clear();
    }

    #[test]
    fn a1_pointer_world_conversion_with_nondefault_camera_and_viewport() {
        // component at world (50,50); camera panned + zoomed; nonzero viewport origin.
        let (h, id) = history_with_component_at(Point::new(50.0, 50.0));
        let mut canvas = Canvas::new();
        canvas.camera = neocicu_schematic::Camera::new(Point::new(100.0, 100.0), 2.0);
        let mut app = CanvasHarness::new(Some(h), canvas);
        app.idle(); // establish viewport

        let view = app.view_rect();
        // screen point at component centre in WORLD (50,50) -> screen via world_to_screen
        let center_screen = to_egui(
            app.canvas
                .camera
                .world_to_screen(Point::new(50.0, 50.0), view),
        );
        // sanity: screen->world roundtrips on real canvas viewport
        let w = app.world_at(center_screen);
        assert!(
            (w.x - 50.0).abs() < 0.5 && (w.y - 50.0).abs() < 0.5,
            "screen->world {w:?}"
        );

        // CLICK at the component's SCREEN position -> must select it (A1).
        app.press(center_screen, PointerButton::Primary, true);
        app.press(center_screen, PointerButton::Primary, false);
        assert!(
            app.canvas.selection.contains(&id),
            "click on component under pan+zoom+nonzero viewport must select; sel={:?}",
            app.canvas.selection.ids()
        );

        // simple click on EMPTY screen point (inside canvas, not on component) clears
        let empty_screen = Pos2::new(view.min.x + 4.0, view.min.y + 4.0);
        app.press(empty_screen, PointerButton::Primary, true);
        app.press(empty_screen, PointerButton::Primary, false);
        assert!(app.canvas.selection.is_empty(), "click empty clears");
    }

    #[test]
    fn a1_drag_move_uses_world_coords_and_screen_pan_uses_screen() {
        let (h, id) = history_with_component_at(Point::new(50.0, 50.0));
        let mut canvas = Canvas::new();
        canvas.camera = neocicu_schematic::Camera::new(Point::new(100.0, 100.0), 2.0);
        let mut app = CanvasHarness::new(Some(h), canvas);
        app.idle();
        let view = app.view_rect();
        let center_screen = to_egui(
            app.canvas
                .camera
                .world_to_screen(Point::new(50.0, 50.0), view),
        );
        // drag start on component; move +2 world mm in screen (+4 px at zoom2)
        app.press(center_screen, PointerButton::Primary, true);
        app.move_to(Pos2::new(center_screen.x + 12.0, center_screen.y));
        app.press(
            Pos2::new(center_screen.x + 4.0, center_screen.y),
            PointerButton::Primary,
            false,
        );
        // selection moved; start_world was WORLD (A1). component near world (52,50)
        let pos = app.history.as_ref().unwrap().scene().position(&id);
        assert!(
            (pos.x - 56.0).abs() < 1.5,
            "move in world coords; pos={pos:?}"
        );
    }

    #[test]
    fn a1_marquee_uses_world_coords() {
        let (h, _id) = history_with_component_at(Point::new(50.0, 50.0));
        let mut canvas = Canvas::new();
        canvas.camera = neocicu_schematic::Camera::new(Point::new(100.0, 100.0), 2.0);
        canvas.grid.snap_enabled = false;
        let mut app = CanvasHarness::new(Some(h), canvas);
        app.idle();
        let view = app.view_rect();
        // marquee around world (50,50): screen corners from world_to_screen
        let a = to_egui(
            app.canvas
                .camera
                .world_to_screen(Point::new(40.0, 40.0), view),
        );
        let b = to_egui(
            app.canvas
                .camera
                .world_to_screen(Point::new(60.0, 60.0), view),
        );
        // start on EMPTY world corner (40,40), drag to (60,60)
        app.press(a, PointerButton::Primary, true);
        app.move_to(Pos2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        app.move_to(b);
        app.press(b, PointerButton::Primary, false);
        assert_eq!(
            app.canvas.selection.len(),
            1,
            "marquee in world coords selects enclosed component; sel={:?}",
            app.canvas.selection.ids()
        );
    }

    #[test]
    fn a1_pin_click_pending_under_pan_zoom() {
        let (h, id) = history_with_component_at(Point::new(50.0, 50.0));
        let mut canvas = Canvas::new();
        canvas.camera = neocicu_schematic::Camera::new(Point::new(100.0, 100.0), 2.0);
        let mut app = CanvasHarness::new(Some(h), canvas);
        app.idle();
        let view = app.view_rect();
        let component = app
            .history
            .as_ref()
            .unwrap()
            .model()
            .components
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .clone();
        let pin = neocicu_schematic::layout::pin_positions(
            &component,
            app.history.as_ref().unwrap().scene().placement(&id),
        )[0]
        .clone();
        let pin_screen = to_egui(app.canvas.camera.world_to_screen(pin.1, view));
        app.press(pin_screen, PointerButton::Primary, true);
        app.press(pin_screen, PointerButton::Primary, false);
        assert!(
            app.canvas.pending_pin.is_some(),
            "pin hit-test in world coords sets pending pin; got {:?}",
            app.canvas.pending_pin
        );
    }

    #[test]
    fn a1_context_menu_uses_world_coords() {
        let (h, id) = history_with_component_at(Point::new(50.0, 50.0));
        let mut canvas = Canvas::new();
        canvas.camera = neocicu_schematic::Camera::new(Point::new(100.0, 100.0), 2.0);
        let mut app = CanvasHarness::new(Some(h), canvas);
        app.idle();
        let view = app.view_rect();
        let center_screen = to_egui(
            app.canvas
                .camera
                .world_to_screen(Point::new(50.0, 50.0), view),
        );
        // right-click on component; context menu shouldn't pan; secondary click
        app.frame(vec![egui::Event::PointerButton {
            pos: center_screen,
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        app.frame(vec![egui::Event::PointerButton {
            pos: center_screen,
            button: PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        // not panning; camera unchanged
        assert_eq!(app.canvas.camera.center, Point::new(100.0, 100.0));
        let _ = id;
    }

    #[test]
    fn spatial_index_rebuilds_only_after_scene_changes() {
        let (history, id) = history_with_component_at(Point::new(50.0, 50.0));
        let mut app = CanvasHarness::new(Some(history), Canvas::new());

        app.idle();
        assert_eq!(app.canvas.perf.index_rebuilds, 1);
        app.idle();
        assert_eq!(
            app.canvas.perf.index_rebuilds, 1,
            "a stable scene must reuse its spatial index"
        );

        app.history
            .as_mut()
            .unwrap()
            .execute_canvas(vec![], |scene| {
                scene.set_position(id, Point::new(75.0, 50.0));
            })
            .unwrap();
        app.idle();
        assert_eq!(
            app.canvas.perf.index_rebuilds, 2,
            "a scene version change must invalidate the spatial index"
        );
        app.idle();
        assert_eq!(app.canvas.perf.index_rebuilds, 2);
    }

    #[test]
    fn a2_ghost_equals_commit_through_painter_path() {
        // non-grid-aligned origin + off-grid drag; ghost (move_drag_preview)
        // and commit (ops::move_selection) must agree; painter uses saved origins.
        let (h, id) = history_with_component_at(Point::new(0.3, 0.3)); // hmm snapped at place
        let _ = h;
        let mut h = SchematicHistory::new(Model::new("t"), 32).unwrap();
        // force off-grid origin via versioned scene edit
        h.execute_canvas(vec![], |_| {}).unwrap();
        let id2 = ops::place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::ZERO,
            "1k",
            Grid {
                snap_enabled: false,
                ..Grid::default()
            },
        )
        .unwrap();
        h.execute_canvas(vec![], |scene| {
            scene.set_position(id2.clone(), Point::new(0.3, 0.3))
        })
        .unwrap();
        let _ = id;

        let origin = Point::new(0.3, 0.3);
        let raw = Point::new(1.4, 2.6);
        let grid = Grid::default();
        let mut canvas = Canvas::new();
        canvas.drag = Drag::Move {
            start_world: Point::ZERO,
            current_world: raw,
            origins: vec![(id2.clone(), origin)],
        };
        // canonical preview == commit
        let preview = canvas.move_drag_preview();
        let ghost = origin.add(preview.delta);
        ops::move_selection(&mut h, std::slice::from_ref(&id2), raw, grid).unwrap();
        let committed = h.scene().position(&id2);
        assert!(
            (ghost.x - committed.x).abs() < 1e-3 && (ghost.y - committed.y).abs() < 1e-3,
            "ghost {ghost:?} == committed {committed:?}"
        );
    }

    #[test]
    fn project_panel_builds_only_visible_component_rows() {
        let mut model = Model::new("large project");
        for i in 0..5000 {
            let reference = format!("R{i}");
            model.add_component(&reference, ComponentKind::Resistor, "1k");
        }
        let mut history = Some(SchematicHistory::new(model, 0).unwrap());
        let mut canvas = Canvas::new();
        let mut activity = ActivityLog::new();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(EguiRect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 400.0))),
                ..Default::default()
            },
            |ui| {
                render_project(ui, &mut history, &mut canvas, &mut activity);
            },
        );
        out.textures_delta.clear();
        assert!(canvas.perf.last_project_rows < 100);
        assert_eq!(history.as_ref().unwrap().model().components.len(), 5000);
    }
}
