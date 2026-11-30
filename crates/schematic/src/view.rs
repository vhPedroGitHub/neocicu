//! Camera: world↔screen transform, pan, zoom-to-cursor, fit, reset.
//!
//! World units are millimetres. Screen units are egui points (HiDPI is applied
//! by egui's `pixels_per_point`, so no DPI factor appears here). `zoom` is
//! screen points per world millimetre; `zoom == 1.0` means 1 mm == 1 pt.

use serde::{Deserialize, Serialize};

use crate::geom::{Point, Rect, Size};

/// Minimum zoom (screen pt per world mm).
pub const MIN_ZOOM: f32 = 0.02;
/// Maximum zoom (screen pt per world mm).
pub const MAX_ZOOM: f32 = 200.0;
/// Zoom used by [`Camera::reset`]; 1 screen pt == 1 world mm.
pub const RESET_ZOOM: f32 = 1.0;

/// A pan/zoom camera over the schematic world.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// World point shown at the centre of the viewport.
    pub center: Point,
    /// Screen points per world millimetre; clamped to `[MIN_ZOOM, MAX_ZOOM]`.
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: Point::ZERO,
            zoom: RESET_ZOOM,
        }
    }
}

impl Camera {
    #[must_use]
    pub fn new(center: Point, zoom: f32) -> Self {
        Self {
            center,
            zoom: clamp_zoom(zoom),
        }
    }

    #[must_use]
    pub fn clamped_zoom(zoom: f32) -> f32 {
        clamp_zoom(zoom)
    }

    /// Project a world point to screen space inside `viewport`.
    #[must_use]
    pub fn world_to_screen(&self, world: Point, viewport: Rect) -> Point {
        let vc = viewport.center();
        Point::new(
            vc.x + (world.x - self.center.x) * self.zoom,
            vc.y + (world.y - self.center.y) * self.zoom,
        )
    }

    /// Project a screen point inside `viewport` back to world space.
    #[must_use]
    pub fn screen_to_world(&self, screen: Point, viewport: Rect) -> Point {
        let vc = viewport.center();
        Point::new(
            self.center.x + (screen.x - vc.x) / self.zoom,
            self.center.y + (screen.y - vc.y) / self.zoom,
        )
    }

    /// Transform a world rect to a screen rect.
    #[must_use]
    pub fn world_rect_to_screen(&self, rect: Rect, viewport: Rect) -> Rect {
        Rect::from_corners(
            self.world_to_screen(rect.min, viewport),
            self.world_to_screen(rect.max, viewport),
        )
    }

    /// World rect currently visible in `viewport`.
    #[must_use]
    pub fn visible_world_rect(&self, viewport: Rect) -> Rect {
        Rect::from_corners(
            self.screen_to_world(viewport.min, viewport),
            self.screen_to_world(viewport.max, viewport),
        )
    }

    /// Pan by a screen-space delta (e.g. mouse drag). Dragging content right
    /// moves the camera left, keeping content under the pointer.
    pub fn pan_by_screen(&mut self, delta_screen: Point) {
        self.center.x -= delta_screen.x / self.zoom;
        self.center.y -= delta_screen.y / self.zoom;
    }

    /// Pan by a world-space delta.
    pub fn pan_by_world(&mut self, delta_world: Point) {
        self.center = self.center.add(delta_world);
    }

    /// Multiply zoom by `factor`, keeping the world point under
    /// `anchor_screen` fixed. `factor > 1` zooms in.
    pub fn zoom_to_cursor(&mut self, anchor_screen: Point, factor: f32, viewport: Rect) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let anchor_world_before = self.screen_to_world(anchor_screen, viewport);
        self.zoom = clamp_zoom(self.zoom * factor);
        let anchor_world_after = self.screen_to_world(anchor_screen, viewport);
        // Shift centre so the anchor world point stays under the cursor.
        self.center = self.center.add(anchor_world_before.sub(anchor_world_after));
    }

    /// Zoom in one step around `anchor_screen`.
    pub fn zoom_in(&mut self, anchor_screen: Point, viewport: Rect) {
        self.zoom_to_cursor(anchor_screen, ZOOM_STEP, viewport);
    }

    /// Zoom out one step around `anchor_screen`.
    pub fn zoom_out(&mut self, anchor_screen: Point, viewport: Rect) {
        self.zoom_to_cursor(anchor_screen, 1.0 / ZOOM_STEP, viewport);
    }

    /// Fit `content` inside `viewport` with `padding_px` screen padding,
    /// centring content. Empty content resets the camera.
    pub fn fit_to_content(&mut self, content: Rect, viewport: Rect, padding_px: f32) {
        let content_w = content.width();
        let content_h = content.height();
        // `Rect::ZERO` is the empty-content sentinel -> reset zoom, keep centre.
        // Other zero-area rects represent a point and must recenter on it.
        if content == Rect::default() {
            self.zoom = RESET_ZOOM;
            return;
        }
        // point rect (zero area at a location) -> centre on point, reset zoom.
        if content_w <= 0.0 && content_h <= 0.0 {
            self.zoom = RESET_ZOOM;
            self.center = content.center();
            return;
        }
        let avail_w = (viewport.width() - padding_px * 2.0).max(1.0);
        let avail_h = (viewport.height() - padding_px * 2.0).max(1.0);
        // zero-width OR zero-height content still fits on the other axis.
        let content_w = content_w.max(f32::EPSILON);
        let content_h = content_h.max(f32::EPSILON);
        let zoom = (avail_w / content_w).min(avail_h / content_h);
        self.zoom = clamp_zoom(zoom);
        self.center = content.center();
    }

    /// Reset to `zoom == RESET_ZOOM`, centred on origin.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Per-step zoom factor for buttons / keyboard.
pub const ZOOM_STEP: f32 = 1.25;

#[must_use]
pub fn clamp_zoom(zoom: f32) -> f32 {
    if !zoom.is_finite() {
        return RESET_ZOOM;
    }
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

/// `viewport` shrunk by `margin`.
#[must_use]
pub fn inset(viewport: Rect, margin: f32) -> Rect {
    let size = Size::new(
        (viewport.width() - margin * 2.0).max(0.0),
        (viewport.height() - margin * 2.0).max(0.0),
    );
    Rect::from_center_size(viewport.center(), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Rect {
        Rect::from_corners(Point::new(0.0, 0.0), Point::new(800.0, 600.0))
    }

    #[test]
    fn roundtrip_world_screen() {
        let cam = Camera::new(Point::new(10.0, -5.0), 2.0);
        let vp = viewport();
        let world = Point::new(13.0, 7.0);
        let screen = cam.world_to_screen(world, vp);
        let back = cam.screen_to_world(screen, vp);
        assert!((back.x - world.x).abs() < 1e-3);
        assert!((back.y - world.y).abs() < 1e-3);
    }

    #[test]
    fn zoom_to_cursor_keeps_anchor_fixed() {
        let mut cam = Camera::new(Point::ZERO, 1.0);
        let vp = viewport();
        let anchor = Point::new(700.0, 120.0);
        let before = cam.screen_to_world(anchor, vp);
        cam.zoom_to_cursor(anchor, 3.0, vp);
        let after = cam.screen_to_world(anchor, vp);
        assert!((before.x - after.x).abs() < 1e-2, "{before:?} {after:?}");
        assert!((before.y - after.y).abs() < 1e-2, "{before:?} {after:?}");
    }

    #[test]
    fn zoom_is_clamped() {
        let mut cam = Camera::new(Point::ZERO, 1.0);
        let vp = viewport();
        cam.zoom_to_cursor(vp.center(), 1e9, vp);
        assert!(cam.zoom <= MAX_ZOOM + f32::EPSILON);
        cam.zoom_to_cursor(vp.center(), 1e-9, vp);
        assert!(cam.zoom >= MIN_ZOOM - f32::EPSILON);
    }

    #[test]
    fn pan_moves_camera_opposite_drag() {
        let mut cam = Camera::new(Point::ZERO, 1.0);
        cam.pan_by_screen(Point::new(10.0, 0.0));
        assert!((cam.center.x + 10.0).abs() < 1e-4);
    }

    #[test]
    fn fit_centres_and_scales() {
        let mut cam = Camera::new(Point::new(100.0, 100.0), 5.0);
        let vp = viewport();
        let content = Rect::from_corners(Point::new(0.0, 0.0), Point::new(100.0, 50.0));
        cam.fit_to_content(content, vp, 20.0);
        assert!((cam.center.x - 50.0).abs() < 1e-3);
        assert!((cam.center.y - 25.0).abs() < 1e-3);
        // scaled to fit width: (800-40)/100 = 7.6, height (600-40)/50=11.2 -> 7.6
        assert!((cam.zoom - 7.6).abs() < 1e-2, "zoom={}", cam.zoom);
    }

    #[test]
    fn fit_to_point_recentres_without_treating_point_as_empty() {
        let mut cam = Camera::new(Point::new(-20.0, 40.0), 3.0);
        let point = Point::new(125.0, -37.0);
        cam.fit_to_content(Rect::from_corners(point, point), viewport(), 20.0);
        assert_eq!(cam.center, point);
        assert_eq!(cam.zoom, RESET_ZOOM);
    }

    #[test]
    fn fit_to_empty_content_resets_zoom_but_keeps_center() {
        let mut cam = Camera::new(Point::new(-20.0, 40.0), 3.0);
        cam.fit_to_content(Rect::default(), viewport(), 20.0);
        assert_eq!(cam.center, Point::new(-20.0, 40.0));
        assert_eq!(cam.zoom, RESET_ZOOM);
    }

    #[test]
    fn reset_restores_default() {
        let mut cam = Camera::new(Point::new(3.0, 3.0), 9.0);
        cam.reset();
        assert_eq!(cam, Camera::default());
    }
}
