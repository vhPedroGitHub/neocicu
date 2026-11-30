//! Headless canvas state + interaction logic. egui-free; the app layer feeds
//! screen→world points and renders. Everything here is pure/testable.

use serde::{Deserialize, Serialize};
use std::time::Duration;

use neocicu_model::ComponentId;

use crate::clipboard::Clipboard;
use crate::geom::Point;
use crate::marquee::MarqueeMode;
use crate::selection::Selection;
use crate::snap::Grid;
use crate::view::Camera;

/// Canvas tool (tool palette). Default `Select`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tool {
    /// Click/marquee select; drag moves selection.
    #[default]
    Select,
    /// Drag on empty to marquee-select (explicit; same gesture as Select).
    Marquee,
    /// Pan with primary drag; no selection changes.
    Pan,
    /// Click two pins to connect them with an orthogonal wire.
    Wire,
}

impl Tool {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Marquee => "Marquee",
            Self::Pan => "Pan",
            Self::Wire => "Wire",
        }
    }
}

/// What is happening during a pointer gesture.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Drag {
    /// Nothing.
    #[default]
    None,
    /// Panning the camera (middle-mouse / space+drag / Pan tool).
    Pan { last_screen: Point },
    /// Marquee rectangle in progress (world coords).
    Marquee {
        start_world: Point,
        current_world: Point,
        /// Shift=add to selection.
        additive: bool,
        /// Selection snapshot at drag start (for live preview + restore).
        base_selection: Selection,
    },
    /// Moving selected components with rubber-band ghost + snap preview.
    Move {
        start_world: Point,
        current_world: Point,
        /// Original positions at drag start (id, origin) for ghost + cancel.
        origins: Vec<(ComponentId, Point)>,
    },
}

impl Drag {
    #[must_use]
    pub fn is_active(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Live snap preview computed during a move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapPreview {
    /// Snapped delta applied to selection.
    pub delta: Point,
    /// Whether grid snapping adjusted the raw delta.
    pub snapped: bool,
}

/// Headless canvas state. `camera`, `selection`, `tool`, `grid`, `snap` and
/// `marquee_mode` are persisted in workspace/session state by the app.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Canvas {
    pub camera: Camera,
    #[serde(default)]
    pub selection: Selection,
    #[serde(default)]
    pub tool: Tool,
    #[serde(default)]
    pub grid: Grid,
    #[serde(default)]
    pub marquee_mode: MarqueeMode,
    /// Clipboard is runtime-only (not persisted).
    #[serde(skip)]
    pub clipboard: Option<Clipboard>,
    /// Pending pin visual placeholder (T-203 no-op). Runtime-only.
    #[serde(skip)]
    pub pending_pin: Option<(ComponentId, String)>,
    /// Current drag. Runtime-only.
    #[serde(skip, default)]
    pub drag: Drag,
    /// Space held = temporary pan. Runtime-only.
    #[serde(skip, default)]
    pub space_down: bool,
    /// Sheet loading state. Runtime-only.
    #[serde(skip, default)]
    pub loading: bool,
    /// Non-blocking error message for inline canvas + Activity. Runtime-only.
    #[serde(skip, default)]
    pub last_error: Option<String>,
    /// Runtime search text for the symbol chooser.
    #[serde(skip, default)]
    pub symbol_search: String,
    /// User-created symbols stored with the canvas workspace state.
    #[serde(default)]
    pub custom_symbols: Vec<crate::symbol::SymbolDefinition>,
    /// Draft fields for the compact custom-symbol editor.
    #[serde(skip, default)]
    pub symbol_draft_name: String,
    #[serde(skip, default)]
    pub net_label_draft: String,
    #[serde(skip, default)]
    pub net_label_global: bool,
    #[serde(skip, default)]
    pub net_label_ground: bool,
    /// Cached spatial index for culling/hit-test; rebuilt on scene change.
    /// Runtime-only, not persisted.
    #[serde(skip, default)]
    pub index_cache: Option<crate::spatial::SpatialIndex>,
    /// `SchematicHistory::scene_version` when `index_cache` was built.
    #[serde(skip, default)]
    pub index_key: u64,
    /// Last canvas viewport (screen rect); for tests + callers. Runtime-only.
    #[serde(skip, default)]
    pub last_viewport: Option<crate::geom::Rect>,
    /// Runtime-only diagnostics for isolated benchmark instrumentation.
    #[serde(skip, default)]
    pub perf: CanvasPerfCounters,
}

/// Counters observed by the opt-in full-shell benchmark; no rendering policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CanvasPerfCounters {
    pub viewport_changes: u64,
    pub index_rebuilds: u64,
    pub last_visible_components: usize,
    pub last_project_rows: usize,
    pub last_workspace_cpu: Duration,
}

impl Canvas {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Compute snapped move delta for a `Move` drag at `current_world`.
    /// Returns `None` unless a `Move` drag is active.
    #[must_use]
    /// **Raw-origin** snap variant. For real drag preview use
    /// [`Canvas::move_drag_preview`] (resulting-origin snap, == commit).
    /// Kept as canonical `snap::move_delta(None, raw, grid)`; NOT the
    /// app painter path.
    pub fn move_preview(&self, start_world: Point, current_world: Point) -> SnapPreview {
        let raw = current_world.sub(start_world);
        let snapped = crate::snap::move_delta(None, raw, self.grid);
        SnapPreview {
            delta: snapped,
            snapped: snapped != raw,
        }
    }

    /// Current marquee rect (world) if a marquee drag is active.
    #[must_use]
    pub fn marquee_rect(&self) -> Option<crate::geom::Rect> {
        match &self.drag {
            Drag::Marquee {
                start_world,
                current_world,
                ..
            } => Some(crate::marquee::marquee_rect(*start_world, *current_world)),
            _ => None,
        }
    }

    /// Rubber-band ghost rects for in-progress move `(id, screen-world-origin + delta)`.
    /// Caller maps to screen. Returns `(id, ghost_origin_world)`.
    #[must_use]
    pub fn move_ghosts(&self) -> Vec<(ComponentId, Point)> {
        match &self.drag {
            Drag::Move {
                start_world,
                current_world,
                origins,
            } => {
                let preview = self.move_preview(*start_world, *current_world);
                origins
                    .iter()
                    .map(|(id, origin)| (id.clone(), origin.add(preview.delta)))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Live snapped move preview for the current `Drag::Move`, matching
    /// `crate::ops::move_selection` commit exactly.
    #[must_use]
    pub fn move_drag_preview(&self) -> SnapPreview {
        match &self.drag {
            Drag::Move {
                start_world,
                current_world,
                origins,
            } => {
                let raw = current_world.sub(*start_world);
                let first = origins.first().map(|(_, o)| *o);
                let delta = crate::snap::move_delta(first, raw, self.grid);
                SnapPreview {
                    delta,
                    snapped: delta != raw,
                }
            }
            _ => SnapPreview {
                delta: Point::ZERO,
                snapped: false,
            },
        }
    }

    /// Snap hint point for the current snapped move delta, if snapping active.
    #[must_use]
    pub fn snap_hint(&self) -> Option<Point> {
        let Drag::Move { origins, .. } = &self.drag else {
            return None;
        };
        let preview = self.move_drag_preview();
        if !preview.snapped || !self.grid.snap_enabled {
            return None;
        }
        origins.first().map(|(_, o)| o.add(preview.delta))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_preview_snaps_delta() {
        let canvas = Canvas::default(); // grid 1.0 snap on
        let p = canvas.move_preview(Point::new(0.0, 0.0), Point::new(1.4, 2.6));
        assert_eq!(p.delta, Point::new(1.0, 3.0));
        assert!(p.snapped);
    }

    #[test]
    fn move_preview_no_snap_when_disabled() {
        let mut canvas = Canvas::default();
        canvas.grid.snap_enabled = false;
        let p = canvas.move_preview(Point::new(0.0, 0.0), Point::new(1.4, 2.6));
        assert_eq!(p.delta, Point::new(1.4, 2.6));
        assert!(!p.snapped);
    }

    #[test]
    fn move_drag_preview_matches_canonical_snap() {
        let canvas = Canvas {
            drag: Drag::Move {
                start_world: Point::new(0.0, 0.0),
                current_world: Point::new(1.4, 2.6),
                origins: vec![(neocicu_model::ComponentId::from("R1"), Point::new(0.0, 0.0))],
            },
            ..Canvas::default()
        };
        let preview = canvas.move_drag_preview();
        let canonical =
            crate::snap::move_delta(Some(Point::ZERO), Point::new(1.4, 2.6), canvas.grid);
        assert_eq!(preview.delta, canonical);
        assert_eq!(preview.delta, Point::new(1.0, 3.0));
    }

    #[test]
    fn serde_roundtrip_persisted_state() {
        let mut c = Canvas::default();
        c.camera.center = Point::new(3.0, 4.0);
        c.grid.size_mm = 2.5;
        let json = serde_json::to_string(&c).unwrap();
        let back: Canvas = serde_json::from_str(&json).unwrap();
        assert_eq!(back.camera.center, Point::new(3.0, 4.0));
        assert_eq!(back.grid.size_mm, 2.5);
    }
}
