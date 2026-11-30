//! Deterministic placeholder symbol layout (no symbol library yet — T-202).
//!
//! Every component gets a simple rectangular placeholder symbol sized by
//! [`ComponentKind`], with pins rendered and hit-tested on the left/right
//! edges. **No electrical meaning** is inferred from pins; placement and
//! connectivity are independent (T-203 owns wiring).

use neocicu_model::{Component, ComponentKind, Pin, PinId, PinKind};

use crate::geom::{Point, Rect, Size};
use crate::scene::Placement;
use crate::symbol::SymbolDefinition;

/// Default placeholder symbol box size in world mm.
pub const DEFAULT_SYMBOL_SIZE: Size = Size::new(10.0, 6.0);
/// Extra extent reserved for pins outside the symbol body.
pub const PIN_LEAD_MM: f32 = 1.5;
/// World-mm hit radius for pin placeholders.
pub const PIN_HIT_RADIUS_MM: f32 = 0.9;
/// World-mm hit padding around the symbol body.
pub const BODY_HIT_PADDING_MM: f32 = 0.6;

/// Placeholder symbol body size for a kind.
#[must_use]
pub fn symbol_size(kind: ComponentKind) -> Size {
    match kind {
        ComponentKind::Resistor
        | ComponentKind::Capacitor
        | ComponentKind::Inductor
        | ComponentKind::Diode
        | ComponentKind::VoltageSource
        | ComponentKind::CurrentSource => Size::new(8.0, 4.0),
        ComponentKind::BjtNpn | ComponentKind::BjtPnp => Size::new(8.0, 8.0),
        ComponentKind::MosfetN | ComponentKind::MosfetP => Size::new(8.0, 8.0),
        ComponentKind::OpAmp | ComponentKind::LogicGate => Size::new(10.0, 8.0),
        ComponentKind::Microcontroller => Size::new(14.0, 12.0),
        ComponentKind::Connector => Size::new(6.0, 6.0),
        _ => DEFAULT_SYMBOL_SIZE,
    }
}

/// Number of default placeholder pins created for a newly placed component.
#[must_use]
pub fn default_pin_count(kind: ComponentKind) -> usize {
    match kind {
        ComponentKind::BjtNpn | ComponentKind::BjtPnp => 3,
        ComponentKind::MosfetN | ComponentKind::MosfetP => 4,
        ComponentKind::OpAmp => 3,
        ComponentKind::LogicGate => 3,
        ComponentKind::Microcontroller => 8,
        ComponentKind::Connector => 1,
        ComponentKind::Other => 0,
        _ => 2,
    }
}

/// Build default placeholder pins for a new component. Passive/unknown
/// electrical typing only; no connectivity. `PinKind::Passive` unless a kind
/// strongly implies otherwise; never invents net semantics.
#[must_use]
pub fn default_pins(kind: ComponentKind) -> Vec<Pin> {
    (0..default_pin_count(kind))
        .map(|i| Pin::new(PinId::new(format!("p{i}")), PinKind::Passive))
        .collect()
}

/// Component body rect (world), excluding pin leads.
#[must_use]
pub fn body_rect(component: &Component, placement: Placement) -> Rect {
    Rect::from_center_size(placement.position, symbol_size(component.kind))
}

#[must_use]
pub fn body_rect_with_symbol(
    component: &Component,
    placement: Placement,
    symbol: Option<&SymbolDefinition>,
) -> Rect {
    match symbol {
        Some(symbol) => Rect::from_center_size(placement.position, symbol.body),
        None => body_rect(component, placement),
    }
}

/// Full component bounds including pin leads (world).
#[must_use]
pub fn component_bounds(component: &Component, placement: Placement) -> Rect {
    body_rect(component, placement).expand(PIN_LEAD_MM)
}

#[must_use]
pub fn component_bounds_with_symbol(
    component: &Component,
    placement: Placement,
    symbol: Option<&SymbolDefinition>,
) -> Rect {
    let Some(symbol) = symbol else {
        return component_bounds(component, placement);
    };
    let mut bounds = body_rect_with_symbol(component, placement, Some(symbol));
    for pin in &symbol.pins {
        let point = placement.position.add(pin.position);
        bounds = bounds.union(Rect::from_center_size(
            point,
            Size::new(PIN_LEAD_MM * 2.0, PIN_LEAD_MM * 2.0),
        ));
    }
    bounds
}

/// Local pin position (component-relative, world mm) for pin index `i` of
/// `count`, deterministic. Pins split across left/right edges; odd extra pin
/// on the right. If `count == 0`, empty.
#[must_use]
pub fn pin_local(component: &Component, index: usize, count: usize) -> Point {
    let size = symbol_size(component.kind);
    let half_w = size.width * 0.5 + PIN_LEAD_MM;
    let half_h = size.height * 0.5;
    // left side count = ceil(count/2), right = floor(count/2)
    let left_n = count.div_ceil(2);
    let right_n = count / 2;
    if index < left_n {
        let t = if left_n <= 1 {
            0.5
        } else {
            (index as f32 + 0.5) / left_n as f32
        };
        Point::new(-half_w, -half_h + t * size.height)
    } else {
        let j = index - left_n;
        let t = if right_n <= 1 {
            0.5
        } else {
            (j as f32 + 0.5) / right_n as f32
        };
        Point::new(half_w, -half_h + t * size.height)
    }
}

/// World pin positions `(pin_id, point)` for a component.
#[must_use]
pub fn pin_positions(component: &Component, placement: Placement) -> Vec<(PinId, Point)> {
    let count = component.pins.len();
    component
        .pins
        .iter()
        .enumerate()
        .map(|(i, pin)| {
            (
                pin.id.clone(),
                placement.position.add(pin_local(component, i, count)),
            )
        })
        .collect()
}

#[must_use]
pub fn pin_positions_with_symbol(
    component: &Component,
    placement: Placement,
    symbol: Option<&SymbolDefinition>,
) -> Vec<(PinId, Point)> {
    let Some(symbol) = symbol else {
        return pin_positions(component, placement);
    };
    component
        .pins
        .iter()
        .enumerate()
        .map(|(index, pin)| {
            let local = symbol
                .pins
                .iter()
                .find(|symbol_pin| symbol_pin.pin.id == pin.id)
                .map(|symbol_pin| symbol_pin.position)
                .or_else(|| symbol.pins.get(index).map(|symbol_pin| symbol_pin.position))
                .unwrap_or(Point::ZERO);
            (pin.id.clone(), placement.position.add(local))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::Component;

    fn two_pin() -> Component {
        Component::new("R1", ComponentKind::Resistor, "1k")
            .with_pins(default_pins(ComponentKind::Resistor))
    }

    #[test]
    fn pins_split_left_right_and_are_deterministic() {
        let c = two_pin();
        let p = Placement::at(Point::new(10.0, 10.0));
        let pins = pin_positions(&c, p);
        assert_eq!(pins.len(), 2);
        // p0 left, p1 right; symmetric about origin x.
        let cx = 10.0;
        assert!(pins[0].1.x < cx);
        assert!(pins[1].1.x > cx);
        assert!((pins[0].1.x - cx + (pins[1].1.x - cx)).abs() < 1e-4);
        assert_eq!(pins, pin_positions(&c, p)); // deterministic
    }

    #[test]
    fn no_pins_no_positions() {
        let c = Component::new("X", ComponentKind::Other, "");
        assert!(pin_positions(&c, Placement::default()).is_empty());
    }

    #[test]
    fn bounds_include_leads() {
        let c = two_pin();
        let b = component_bounds(&c, Placement::at(Point::ZERO));
        let body = body_rect(&c, Placement::at(Point::ZERO));
        assert!(b.width() > body.width());
    }
}
