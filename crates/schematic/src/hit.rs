//! Hit-testing over the scene. Topmost (most recently placed) component wins.

use neocicu_model::{ComponentId, Model, PinId};

use crate::geom::Point;
use crate::layout::{
    component_bounds_with_symbol, pin_positions_with_symbol, BODY_HIT_PADDING_MM, PIN_HIT_RADIUS_MM,
};
use crate::scene::Scene;

/// What is under a point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Empty sheet.
    Empty,
    /// Component body.
    Component(ComponentId),
    /// A pin placeholder (no wiring; T-203).
    Pin { component: ComponentId, pin: PinId },
}

impl Hit {
    /// Component id if a component or its pin was hit.
    #[must_use]
    pub fn component(&self) -> Option<&ComponentId> {
        match self {
            Self::Empty => None,
            Self::Component(id) | Self::Pin { component: id, .. } => Some(id),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
}

/// Hit-test `point` (world). `tolerance_mm` adds slack. Pins are tested first
/// on the topmost component, then body. Later components are on top.
#[must_use]
pub fn hit_test(scene: &Scene, model: &Model, point: Point, tolerance_mm: f32) -> Hit {
    for component in model.components.iter().rev() {
        let placement = scene.placement(&component.id);
        // pins first
        for (pin_id, pin_point) in
            pin_positions_with_symbol(component, placement, scene.symbol(&component.id))
        {
            if point.sub(pin_point).length() <= PIN_HIT_RADIUS_MM + tolerance_mm {
                return Hit::Pin {
                    component: component.id.clone(),
                    pin: pin_id,
                };
            }
        }
        if component_bounds_with_symbol(component, placement, scene.symbol(&component.id))
            .expand(BODY_HIT_PADDING_MM + tolerance_mm)
            .contains(point)
        {
            return Hit::Component(component.id.clone());
        }
    }
    Hit::Empty
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::default_pins;
    use neocicu_model::ComponentKind;

    fn fixture() -> (Model, Scene) {
        let mut model = Model::new("t");
        model.add(
            neocicu_model::Component::new("R1", ComponentKind::Resistor, "1k")
                .with_pins(default_pins(ComponentKind::Resistor)),
        );
        let mut scene = Scene::new();
        scene.sync_with_model(&model);
        scene.set_position(ComponentId::from("R1"), Point::new(10.0, 10.0));
        (model, scene)
    }

    #[test]
    fn hit_body_pin_and_empty() {
        let (model, scene) = fixture();
        // body centre
        assert_eq!(
            hit_test(&scene, &model, Point::new(10.0, 10.0), 0.0),
            Hit::Component(ComponentId::from("R1"))
        );
        // far away
        assert!(hit_test(&scene, &model, Point::new(500.0, 500.0), 0.0).is_empty());
        // a pin
        let component = &model.components[0];
        let pins = crate::layout::pin_positions(component, scene.placement(&component.id));
        let (pin_id, pin_pos) = pins[0].clone();
        match hit_test(&scene, &model, pin_pos, 0.0) {
            Hit::Pin { component, pin } => {
                assert_eq!(component, ComponentId::from("R1"));
                assert_eq!(pin, pin_id);
            }
            other => panic!("expected pin, got {other:?}"),
        }
    }
}
