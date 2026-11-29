//! Grid and snapping. World units are millimetres. Snapping is purely
//! geometric — it has no effect on electrical connectivity (that is T-203).

use serde::{Deserialize, Serialize};

use crate::geom::Point;

/// Default grid pitch in world millimetres.
pub const DEFAULT_GRID_MM: f32 = 1.0;
/// Minimum allowed grid pitch.
pub const MIN_GRID_MM: f32 = 0.01;

/// Grid display + snap configuration.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    /// Grid pitch in world mm.
    pub size_mm: f32,
    /// Whether the background grid is drawn.
    pub visible: bool,
    /// Whether placements/deltas snap to the grid.
    pub snap_enabled: bool,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            size_mm: DEFAULT_GRID_MM,
            visible: true,
            snap_enabled: true,
        }
    }
}

impl Grid {
    #[must_use]
    pub fn pitch(self) -> f32 {
        if self.size_mm.is_finite() && self.size_mm >= MIN_GRID_MM {
            self.size_mm
        } else {
            DEFAULT_GRID_MM
        }
    }

    /// Snap `value` to the nearest multiple of pitch when snapping is enabled.
    #[must_use]
    pub fn snap_value(self, value: f32) -> f32 {
        if self.snap_enabled {
            snap_to(value, self.pitch())
        } else {
            value
        }
    }

    #[must_use]
    pub fn snap_point(self, point: Point) -> Point {
        if self.snap_enabled {
            Point::new(
                snap_to(point.x, self.pitch()),
                snap_to(point.y, self.pitch()),
            )
        } else {
            point
        }
    }

    /// Snap a movement delta to the grid pitch.
    #[must_use]
    pub fn snap_delta(self, delta: Point) -> Point {
        self.snap_point(delta)
    }

    /// Common grid presets in world mm.
    #[must_use]
    pub fn presets() -> &'static [f32] {
        &[0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
    }
}

/// Round `value` to the nearest multiple of `pitch`. Non-finite pitch returns
/// `value`; non-finite `value` returns `value`.
#[must_use]
pub fn snap_to(value: f32, pitch: f32) -> f32 {
    if !value.is_finite() || !pitch.is_finite() || pitch <= 0.0 {
        return value;
    }
    (value / pitch).round() * pitch
}

/// Canonical snapped move delta. If `origin` is known, snap the *resulting*
/// origin (`origin + raw`) to grid and return effective delta; else snap `raw`.
/// Used identically by live ghost preview and commit so they match exactly.
#[must_use]
pub fn move_delta(origin: Option<Point>, raw: Point, grid: Grid) -> Point {
    if !grid.snap_enabled {
        return raw;
    }
    match origin {
        Some(o) => grid.snap_point(o.add(raw)).sub(o),
        None => grid.snap_delta(raw),
    }
}

/// Snapping mode used by marquee/move (visual hint text mirrors this).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapMode {
    /// Snap component origins to the grid.
    #[default]
    Origin,
    /// Snap both origin and moved delta to the grid.
    OriginAndDelta,
    /// No snapping (grid still drawn).
    Off,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_rounds_to_pitch() {
        assert!((snap_to(1.2, 1.0) - 1.0).abs() < 1e-6);
        assert!((snap_to(1.6, 1.0) - 2.0).abs() < 1e-6);
        assert!((snap_to(-1.6, 1.0) + 2.0).abs() < 1e-6);
        assert!(
            (snap_to(1.234, 0.5) - 1.0).abs() < 1e-6 || (snap_to(1.234, 0.5) - 1.5).abs() < 1e-6
        );
    }

    #[test]
    fn disabled_grid_passes_through() {
        let grid = Grid {
            snap_enabled: false,
            ..Grid::default()
        };
        assert_eq!(
            grid.snap_point(Point::new(1.23, 4.56)),
            Point::new(1.23, 4.56)
        );
    }

    #[test]
    fn snap_point_snaps_both_axes() {
        let grid = Grid::default();
        assert_eq!(grid.snap_point(Point::new(1.4, 2.6)), Point::new(1.0, 3.0));
    }

    #[test]
    fn non_finite_is_safe() {
        assert!(snap_to(f32::NAN, 1.0).is_nan()); // non-finite value passes through
        assert!(snap_to(1.0, f32::NAN).is_finite());
        assert!(snap_to(1.0, -1.0).is_finite());
        assert!(snap_to(1.0, 0.0).is_finite());
    }
}
