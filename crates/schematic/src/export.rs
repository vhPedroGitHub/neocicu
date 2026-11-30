//! Schematic interchange exporters for SPICE text and SVG vector drawings.

use std::collections::BTreeMap;

use neocicu_model::netlist::{Design, NetId, NetlistError, Sheet};
use neocicu_model::{ComponentId, ComponentKind, Model, PinId};

use crate::layout::{component_bounds_with_symbol, pin_positions_with_symbol};
use crate::{Point, Rect, Scene, WiringGraph};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpicePrimitive {
    Resistor,
    Capacitor,
    Inductor,
    VoltageSource,
    CurrentSource,
    Diode { model: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpiceBinding {
    pub component: ComponentId,
    pub positive_pin: PinId,
    pub negative_pin: PinId,
    pub primitive: SpicePrimitive,
    /// Caller-supplied SPICE value or model token; no values are inferred.
    pub value: String,
}

#[derive(Debug)]
pub enum SpiceExportError {
    Netlist(NetlistError),
    UnsupportedHierarchy,
    MissingBinding(ComponentId),
    DuplicateBinding(ComponentId),
    KindMismatch(ComponentId),
    InvalidReference(ComponentId),
    InvalidToken(ComponentId),
    UnconnectedPin { component: ComponentId, pin: PinId },
}

/// Export only explicitly bound two-terminal devices; model cards and numeric
/// parameter interpretation remain caller responsibilities.
pub fn export_spice(
    model: &Model,
    wiring: &WiringGraph,
    bindings: &[SpiceBinding],
) -> Result<String, SpiceExportError> {
    let sheet = wiring.to_sheet(model);
    let mut design = Design::default();
    design.sheets.insert("root".into(), sheet);
    let flat = design.flatten("root").map_err(SpiceExportError::Netlist)?;
    let mut by_component = BTreeMap::new();
    for binding in bindings {
        if by_component
            .insert(binding.component.clone(), binding)
            .is_some()
        {
            return Err(SpiceExportError::DuplicateBinding(
                binding.component.clone(),
            ));
        }
    }
    let mut node_names = BTreeMap::new();
    let mut next_node = 1usize;
    for net in flat.nets().keys() {
        let name = if *net == NetId::Ground {
            "0".to_string()
        } else {
            let name = format!("N{next_node}");
            next_node += 1;
            name
        };
        node_names.insert(net.clone(), name);
    }
    let mut output =
        String::from("* Neocicu SPICE netlist; values and models supplied by caller\n");
    for (reference, component) in flat.components() {
        if !reference.path.is_empty() {
            return Err(SpiceExportError::UnsupportedHierarchy);
        }
        let binding = by_component
            .get(&reference.local)
            .ok_or_else(|| SpiceExportError::MissingBinding(reference.local.clone()))?;
        if !kind_matches(component.kind, &binding.primitive) {
            return Err(SpiceExportError::KindMismatch(reference.local.clone()));
        }
        if !valid_spice_token(&component.reference)
            || !reference_matches_primitive(&component.reference, &binding.primitive)
        {
            return Err(SpiceExportError::InvalidReference(reference.local.clone()));
        }
        if !matches!(&binding.primitive, SpicePrimitive::Diode { .. })
            && !valid_spice_token(&binding.value)
        {
            return Err(SpiceExportError::InvalidToken(reference.local.clone()));
        }
        let positive = flat
            .net_for_pin(reference, &binding.positive_pin)
            .ok_or_else(|| SpiceExportError::UnconnectedPin {
                component: reference.local.clone(),
                pin: binding.positive_pin.clone(),
            })?;
        let negative = flat
            .net_for_pin(reference, &binding.negative_pin)
            .ok_or_else(|| SpiceExportError::UnconnectedPin {
                component: reference.local.clone(),
                pin: binding.negative_pin.clone(),
            })?;
        let positive = &node_names[positive];
        let negative = &node_names[negative];
        let line = match &binding.primitive {
            SpicePrimitive::Resistor
            | SpicePrimitive::Capacitor
            | SpicePrimitive::Inductor
            | SpicePrimitive::VoltageSource
            | SpicePrimitive::CurrentSource => format!(
                "{} {positive} {negative} {}",
                component.reference, binding.value
            ),
            SpicePrimitive::Diode { model } if valid_spice_token(model) => {
                format!("{} {positive} {negative} {model}", component.reference)
            }
            SpicePrimitive::Diode { .. } => {
                return Err(SpiceExportError::InvalidToken(reference.local.clone()))
            }
        };
        output.push_str(&line);
        output.push('\n');
    }
    output.push_str(".end\n");
    Ok(output)
}

fn kind_matches(kind: ComponentKind, primitive: &SpicePrimitive) -> bool {
    match primitive {
        SpicePrimitive::Resistor => kind == ComponentKind::Resistor,
        SpicePrimitive::Capacitor => kind == ComponentKind::Capacitor,
        SpicePrimitive::Inductor => kind == ComponentKind::Inductor,
        SpicePrimitive::VoltageSource => kind == ComponentKind::VoltageSource,
        SpicePrimitive::CurrentSource => kind == ComponentKind::CurrentSource,
        SpicePrimitive::Diode { .. } => kind == ComponentKind::Diode,
    }
}

fn valid_spice_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-'))
}

fn reference_matches_primitive(reference: &str, primitive: &SpicePrimitive) -> bool {
    let expected = match primitive {
        SpicePrimitive::Resistor => 'R',
        SpicePrimitive::Capacitor => 'C',
        SpicePrimitive::Inductor => 'L',
        SpicePrimitive::VoltageSource => 'V',
        SpicePrimitive::CurrentSource => 'I',
        SpicePrimitive::Diode { .. } => 'D',
    };
    reference
        .chars()
        .next()
        .is_some_and(|first| first.eq_ignore_ascii_case(&expected))
}

/// Export a sheet as a scalable vector drawing. Pixel output is intentionally
/// left to the caller's rasterizer; this function emits geometry only.
pub fn export_svg(
    model: &Model,
    scene: &Scene,
    width: u32,
    height: u32,
) -> Result<String, SvgExportError> {
    if width <= 20 || height <= 20 {
        return Err(SvgExportError::InvalidSize);
    }
    let mut bounds: Option<Rect> = None;
    for component in &model.components {
        let item = component_bounds_with_symbol(
            component,
            scene.placement(&component.id),
            scene.symbol(&component.id),
        );
        bounds = Some(bounds.map_or(item, |current| current.union(item)));
    }
    for wire in &scene.wiring.wires {
        for point in &wire.vertices {
            let item = Rect::from_corners(*point, *point);
            bounds = Some(bounds.map_or(item, |current| current.union(item)));
        }
    }
    let bounds = bounds
        .unwrap_or(Rect::from_corners(
            Point::new(-10.0, -10.0),
            Point::new(10.0, 10.0),
        ))
        .expand(5.0);
    let scale = ((width as f32 - 20.0) / bounds.width().max(1.0))
        .min((height as f32 - 20.0) / bounds.height().max(1.0));
    let map = |point: Point| {
        (
            (point.x - bounds.min.x) * scale + 10.0,
            (bounds.max.y - point.y) * scale + 10.0,
        )
    };
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><rect width=\"100%\" height=\"100%\" fill=\"white\"/><g fill=\"none\" stroke=\"#202833\" stroke-width=\"1.4\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n");
    for wire in &scene.wiring.wires {
        for pair in wire.vertices.windows(2) {
            let (x1, y1) = map(pair[0]);
            let (x2, y2) = map(pair[1]);
            svg.push_str(&format!(
                "<path d=\"M{x1:.2},{y1:.2} L{x2:.2},{y2:.2}\"/>\n"
            ));
        }
    }
    for bus in &scene.wiring.buses {
        let (x1, y1) = map(bus.start);
        let (x2, y2) = map(bus.end);
        svg.push_str(&format!(
            "<path d=\"M{x1:.2},{y1:.2} L{x2:.2},{y2:.2}\" stroke-width=\"3\"/>\n"
        ));
    }
    for entry in &scene.wiring.bus_entries {
        if let Some(bus) = scene.wiring.buses.iter().find(|bus| bus.id == entry.bus) {
            let (x1, y1) = map(bus.start);
            let (x2, y2) = map(entry.at);
            svg.push_str(&format!(
                "<path d=\"M{x1:.2},{y1:.2} L{x2:.2},{y2:.2}\" stroke-width=\"1\"/>\n"
            ));
        }
    }
    for (component, pin) in &scene.wiring.no_connect {
        let node = crate::WireNode::Pin {
            component: component.clone(),
            pin: pin.clone(),
        };
        if let Some(point) = label_position(model, scene, &node) {
            let (x, y) = map(point);
            svg.push_str(&format!("<path d=\"M{:.2},{:.2} l6,6 m0,-6 l-6,6\" stroke=\"#bd2636\" stroke-width=\"1.6\"/>\n", x - 3.0, y - 3.0));
        }
    }
    for component in &model.components {
        let placement = scene.placement(&component.id);
        let symbol = scene.symbol(&component.id);
        let center = placement.position;
        let symbol_size = symbol.map_or_else(
            || crate::layout::symbol_size(component.kind),
            |definition| definition.body,
        );
        if let Some(symbol) = symbol.filter(|symbol| !symbol.graphics.is_empty()) {
            for graphic in &symbol.graphics {
                match graphic {
                    crate::symbol::SymbolGraphic::Line { from, to } => {
                        svg_line(&mut svg, map(center.add(*from)), map(center.add(*to)))
                    }
                    crate::symbol::SymbolGraphic::Circle {
                        center: point,
                        radius,
                    } => {
                        let (x, y) = map(center.add(*point));
                        svg.push_str(&format!(
                            "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"{:.2}\"/>\n",
                            radius * scale
                        ));
                    }
                    crate::symbol::SymbolGraphic::Polyline { points, closed } => {
                        let coords = points
                            .iter()
                            .map(|point| {
                                let (x, y) = map(center.add(*point));
                                format!("{x:.2},{y:.2}")
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        let tag = if *closed { "polygon" } else { "polyline" };
                        svg.push_str(&format!("<{tag} points=\"{coords}\"/>\n"));
                    }
                }
            }
        } else {
            let (x, y) = map(Point::new(
                center.x - symbol_size.width * 0.5,
                center.y + symbol_size.height * 0.5,
            ));
            svg.push_str(&format!(
                "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{:.2}\" height=\"{:.2}\"/>\n",
                symbol_size.width * scale,
                symbol_size.height * scale
            ));
        }
        for (_, point) in pin_positions_with_symbol(component, placement, symbol) {
            let (x, y) = map(point);
            svg.push_str(&format!(
                "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"1.6\" fill=\"#202833\"/>\n"
            ));
        }
        let (x, y) = map(Point::new(
            center.x,
            center.y + symbol_size.height * 0.5 + 2.5,
        ));
        svg.push_str(&format!("<text x=\"{x:.2}\" y=\"{y:.2}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"10\" fill=\"#202833\">{}</text>\n", xml_escape(&format!("{} {}", component.reference, component.value))));
    }
    for label in &scene.wiring.labels {
        if let Some(point) = label_position(model, scene, &label.at) {
            let (x, y) = map(point);
            let text = if label.ground { "GND" } else { &label.name };
            svg.push_str(&format!("<text x=\"{x:.2}\" y=\"{y:.2}\" font-family=\"sans-serif\" font-size=\"9\" fill=\"#202833\">{}</text>\n", xml_escape(text)));
        }
    }
    svg.push_str("</g></svg>\n");
    Ok(svg)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgExportError {
    InvalidSize,
}

fn svg_line(svg: &mut String, from: (f32, f32), to: (f32, f32)) {
    svg.push_str(&format!(
        "<path d=\"M{:.2},{:.2} L{:.2},{:.2}\"/>\n",
        from.0, from.1, to.0, to.1
    ));
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn label_position(model: &Model, scene: &Scene, node: &crate::WireNode) -> Option<Point> {
    match node {
        crate::WireNode::Pin { component, pin } => {
            let data = model.components.iter().find(|item| &item.id == component)?;
            pin_positions_with_symbol(data, scene.placement(component), scene.symbol(component))
                .into_iter()
                .find(|(id, _)| id == pin)
                .map(|(_, point)| point)
        }
        crate::WireNode::Junction(id) => scene.wiring.wires.iter().find_map(|wire| {
            if matches!(&wire.start, crate::WireNode::Junction(found) if found == id) {
                return wire.vertices.first().copied();
            }
            if matches!(&wire.end, crate::WireNode::Junction(found) if found == id) {
                return wire.vertices.last().copied();
            }
            None
        }),
    }
}

pub fn as_model_sheet(model: &Model, wiring: &WiringGraph) -> Sheet {
    wiring.to_sheet(model)
}
