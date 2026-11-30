//! Marquee (rubber-band rectangle) selection. Default rule: **fully enclosed**
//! components are selected; `MarqueeMode::Touching` selects anything the
//! rectangle intersects. `Shift` add-to-selection is applied by the caller.

use neocicu_model::{ComponentId, Model};

use crate::geom::{Point, Rect};
use crate::layout::component_bounds_with_symbol;
use crate::scene::Scene;

/// Marquee selection rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MarqueeMode {
    /// Only components fully enclosed by the rectangle are selected.
    #[default]
    Enclosed,
    /// Components merely touching the rectangle are selected.
    Touching,
}

/// Normalised rect from two drag corners.
#[must_use]
pub fn marquee_rect(a: Point, b: Point) -> Rect {
    Rect::from_corners(a, b)
}

/// Components selected by `rect` under `mode`.
#[must_use]
pub fn marquee_select(
    scene: &Scene,
    model: &Model,
    rect: Rect,
    mode: MarqueeMode,
) -> Vec<ComponentId> {
    let mut out = Vec::new();
    for component in &model.components {
        let bounds = component_bounds_with_symbol(
            component,
            scene.placement(&component.id),
            scene.symbol(&component.id),
        );
        let hit = match mode {
            MarqueeMode::Enclosed => rect.encloses(bounds),
            MarqueeMode::Touching => rect.intersects(bounds),
        };
        if hit {
            out.push(component.id.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    fn fixture() -> (Model, Scene) {
        let mut model = Model::new("t");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        model.add_component("R2", ComponentKind::Resistor, "1k");
        let mut scene = Scene::new();
        scene.sync_with_model(&model);
        scene.set_position(ComponentId::from("R1"), Point::new(0.0, 0.0));
        scene.set_position(ComponentId::from("R2"), Point::new(100.0, 0.0));
        (model, scene)
    }

    #[test]
    fn enclosed_requires_full_containment() {
        let (model, scene) = fixture();
        let rect = Rect::from_corners(Point::new(-100.0, -100.0), Point::new(50.0, 50.0));
        let ids = marquee_select(&scene, &model, rect, MarqueeMode::Enclosed);
        assert_eq!(ids, vec![ComponentId::from("R1")]);
    }

    #[test]
    fn touching_includes_partial_overlap() {
        let (model, scene) = fixture();
        // rect clips R1's edge only
        let rect = Rect::from_corners(Point::new(4.0, -1.0), Point::new(50.0, 1.0));
        assert!(marquee_select(&scene, &model, rect, MarqueeMode::Enclosed).is_empty());
        assert_eq!(
            marquee_select(&scene, &model, rect, MarqueeMode::Touching),
            vec![ComponentId::from("R1")]
        );
    }
}
