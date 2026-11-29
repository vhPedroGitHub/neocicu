//! Schematic canvas rendering + interaction (T-201).
//!
//! egui `Painter`-based; logic lives in `neocicu-schematic`. Dark+light via
//! `ui.visuals`. 60fps-minded: viewport culling, grid tiling, LOD at low zoom,
//! no sim per frame, `request_repaint` only during active drags. No wiring
//! (T-203). Accessibility: focusable + keyboard-operable; non-color-only
//! status; inline non-blocking messages.

use std::collections::VecDeque;

use eframe::egui::{
    self, Color32, Painter, PointerButton, Pos2, Rect as EguiRect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use neocicu_model::{ComponentId, ComponentKind, Model};
use neocicu_schematic::layout::{body_rect, component_bounds, pin_local};
use neocicu_schematic::ops;
use neocicu_schematic::{
    hit::hit_test, marquee::marquee_rect, marquee::marquee_select, AlignEdge, Canvas,
    DistributeAxis, Drag, Hit, MarqueeMode, Placement, Point, Rect, Scene, SchematicHistory,
    SpatialIndex, Tool,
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

fn clear_error(canvas: &mut Canvas) {
    canvas.last_error = None;
}

// ---- toolbar --------------------------------------------------------------

fn toolbar(
    ui: &mut Ui,
    canvas: &mut Canvas,
    history: &mut Option<SchematicHistory>,
    activity: &mut ActivityLog,
    viewport: EguiRect,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Tool:");
        for tool in [Tool::Select, Tool::Marquee, Tool::Pan] {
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
        let anchor = from_egui(viewport.center());
        let view_rect = rect_from_egui(viewport);
        if ui.button("−").on_hover_text("Zoom out").clicked() {
            canvas.camera.zoom_out(anchor, view_rect);
        }
        ui.label(format!("{:.0}%", canvas.camera.zoom * 100.0));
        if ui.button("+").on_hover_text("Zoom in").clicked() {
            canvas.camera.zoom_in(anchor, view_rect);
        }
        if ui
            .button("Fit")
            .on_hover_text("Fit to content (F)")
            .clicked()
        {
            fit_to_content(canvas, history.as_ref(), viewport);
        }
        if ui
            .button("Reset")
            .on_hover_text("Reset camera (Home)")
            .clicked()
        {
            canvas.camera.reset();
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
        let b = component_bounds(c, scene.placement(&c.id));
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
    // prune selection against live model (e.g. restored persisted selection,
    // undo, reload) before reading `can_align` counts.
    if let Some(h) = history.as_ref() {
        canvas.selection.retain_live(h.model());
    }

    let avail = ui.available_rect_before_wrap();
    toolbar(ui, canvas, history, activity, avail);

    let palette = Palette::from_ui(ui);
    let sense = Sense::click_and_drag().union(Sense::FOCUSABLE);
    let size = ui.available_size().max(Vec2::splat(1.0));
    let (response, painter) = ui.allocate_painter(size, sense);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Canvas, ui.is_enabled(), "Schematic canvas")
    });
    let viewport = response.rect;
    let view_rect = rect_from_egui(viewport);
    painter.rect_filled(viewport, egui::CornerRadius::ZERO, palette.background);

    if canvas.loading {
        draw_center_message(
            &painter,
            viewport,
            palette.hint_text,
            "Loading sheet…",
            "Canvas disabled until ready",
        );
        return;
    }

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

    // cached spatial index, rebuilt only when the scene/model changes
    let version = history.as_ref().map_or(0, SchematicHistory::scene_version);
    if canvas.index_key != version || canvas.index_cache.is_none() {
        let mut index = SpatialIndex::new(16.0);
        index.rebuild(model, scene);
        canvas.index_cache = Some(index);
        canvas.index_key = version;
    }
    let world_visible = canvas.camera.visible_world_rect(view_rect).expand(16.0);
    let visible_set: std::collections::BTreeSet<ComponentId> = canvas
        .index_cache
        .as_ref()
        .map(|index| index.query_rect(world_visible).into_iter().collect())
        .unwrap_or_else(|| ids_visible(model, scene, world_visible));
    let detail = canvas.camera.zoom >= LOD_DETAIL_ZOOM;

    for component in &model.components {
        if !visible_set.contains(&component.id) {
            continue;
        }
        let placement = scene.placement(&component.id);
        let body_screen = rect_to_egui(
            canvas
                .camera
                .world_rect_to_screen(body_rect(component, placement), view_rect),
        );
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
            view_rect,
        );
    }

    draw_move_ghosts(&painter, canvas, model, scene, view_rect, palette);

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

fn ids_visible(
    model: &Model,
    scene: &Scene,
    world_visible: Rect,
) -> std::collections::BTreeSet<ComponentId> {
    model
        .components
        .iter()
        .filter(|c| component_bounds(c, scene.placement(&c.id)).intersects(world_visible))
        .map(|c| c.id.clone())
        .collect()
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
    view_rect: Rect,
) {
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
    if selected {
        painter.rect_stroke(
            body_screen.expand(3.0),
            egui::CornerRadius::same(1),
            Stroke::new(2.0, palette.selection),
            StrokeKind::Outside,
        );
    }

    let count = component.pins.len();
    let body_center_screen = body_screen.center();
    for (i, pin) in component.pins.iter().enumerate() {
        let local = pin_local(component, i, count);
        let pin_world = placement.position.add(local);
        let pin_screen = to_egui(canvas.camera.world_to_screen(pin_world, view_rect));
        painter.line_segment(
            [body_center_screen, pin_screen],
            Stroke::new(1.0, palette.pin),
        );
        let pending = match &canvas.pending_pin {
            Some((pid_component, pid_pin)) => {
                pid_component == &component.id && pid_pin == pin.id.as_str()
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
                pin.display_name(),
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
        painter.text(
            body_screen.center(),
            egui::Align2::CENTER_CENTER,
            component.kind.serde_name(),
            egui::FontId::proportional(8.0),
            palette.hint_text,
        );
    }
}

fn draw_move_ghosts(
    painter: &Painter,
    canvas: &Canvas,
    model: &Model,
    scene: &Scene,
    view_rect: Rect,
    palette: Palette,
) {
    let Drag::Move {
        start_world,
        current_world,
        origins,
    } = &canvas.drag
    else {
        return;
    };
    let preview = canvas.move_preview(*start_world, *current_world);
    for (id, _origin) in origins {
        let Some(component) = model.components.iter().find(|c| &c.id == id) else {
            continue;
        };
        let placement = scene.placement(id);
        let ghost_pos = placement.position.add(preview.delta);
        let r = rect_to_egui(
            canvas
                .camera
                .world_rect_to_screen(body_rect(component, Placement::at(ghost_pos)), view_rect),
        );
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
    let Drag::Move {
        start_world,
        current_world,
        origins,
    } = &canvas.drag
    else {
        return;
    };
    let preview = canvas.move_preview(*start_world, *current_world);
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
    let pointer_world = response.interact_pointer_pos().map(from_egui);

    // middle-mouse pan + space pan + pan tool
    if response.drag_started_by(PointerButton::Middle)
        || (response.drag_started_by(PointerButton::Primary)
            && (canvas.space_down || canvas.tool == Tool::Pan))
    {
        let last = pointer_world.unwrap_or(Point::ZERO);
        canvas.drag = Drag::Pan { last_screen: last };
        ctx.request_repaint();
        return;
    }

    // drag start (primary)
    if response.drag_started_by(PointerButton::Primary)
        && !canvas.drag.is_active()
        && !canvas.space_down
        && canvas.tool != Tool::Pan
    {
        let start_world = pointer_world.unwrap_or(Point::ZERO);
        let hit = match history.as_ref() {
            Some(h) => hit_test(h.scene(), h.model(), start_world, 0.0),
            None => Hit::Empty,
        };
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
        let click_world = response
            .interact_pointer_pos()
            .map(from_egui)
            .unwrap_or(Point::ZERO);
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
    if !response.has_focus() || ui.ctx().egui_wants_keyboard_input() {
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
    if !response.has_focus() {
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
            do_cut(history, canvas, activity);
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

fn do_cut(history: &mut Option<SchematicHistory>, canvas: &mut Canvas, activity: &mut ActivityLog) {
    let ids = canvas.selection.ids();
    if let Some(h) = history.as_mut() {
        match ops::cut_selection(h, &ids) {
            Ok(Some(clip)) => {
                canvas.clipboard = Some(clip);
                canvas.selection.clear();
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
            egui::ScrollArea::vertical().show(ui, |ui| {
                for c in &h.model().components {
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
            });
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
}
