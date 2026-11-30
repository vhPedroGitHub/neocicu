//! Editable wire geometry with an explicit conversion to the model netlist.
//!
//! Coordinates describe the visible route only. Electrical identity is carried
//! by stable component/pin or junction IDs, never inferred from pixel overlap.

use std::collections::{BTreeMap, BTreeSet};

use neocicu_model::netlist::{Endpoint, NetDeclaration, Sheet, Terminal, Wire};
use neocicu_model::{ComponentId, Model, PinId};
use serde::{Deserialize, Serialize};

use crate::Point;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WireNode {
    Pin { component: ComponentId, pin: PinId },
    Junction(String),
}

impl WireNode {
    fn endpoint(&self) -> Endpoint {
        match self {
            Self::Pin { component, pin } => Endpoint::pin(component.clone(), pin.clone()),
            Self::Junction(id) => Endpoint::from(Terminal::Junction(id.clone())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WirePath {
    pub id: String,
    pub start: WireNode,
    pub end: WireNode,
    /// Orthogonal or user-routed vertices in world millimetres, including ends.
    pub vertices: Vec<Point>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetLabel {
    pub id: String,
    pub name: String,
    pub at: WireNode,
    pub global: bool,
    pub ground: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BusPath {
    pub id: String,
    pub name: String,
    pub start: Point,
    pub end: Point,
    pub members: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BusEntry {
    pub id: String,
    pub bus: String,
    /// Member signal name, such as `D0` or `address[3]`.
    pub member: String,
    pub at: Point,
    pub node: WireNode,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WiringGraph {
    pub wires: Vec<WirePath>,
    pub labels: Vec<NetLabel>,
    pub buses: Vec<BusPath>,
    #[serde(default)]
    pub bus_entries: Vec<BusEntry>,
    pub no_connect: BTreeSet<(ComponentId, PinId)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WiringError {
    EmptyId,
    EmptyNetName,
    DuplicateWire(String),
    DuplicateLabel(String),
    DuplicateBus(String),
    DuplicateBusEntry(String),
    InvalidRoute(String),
    InvalidBus(String),
    UnknownBus(String),
    InvalidBusMember(String),
    NoConnectAlreadyWired(ComponentId, PinId),
}

impl WiringGraph {
    pub fn sync_with_model(&mut self, model: &Model) {
        let valid_pins: BTreeSet<_> = model
            .components
            .iter()
            .flat_map(|component| {
                component
                    .pins
                    .iter()
                    .map(move |pin| (component.id.clone(), pin.id.clone()))
            })
            .collect();
        let valid_node = |node: &WireNode| match node {
            WireNode::Pin { component, pin } => {
                valid_pins.contains(&(component.clone(), pin.clone()))
            }
            WireNode::Junction(_) => true,
        };
        self.wires
            .retain(|wire| valid_node(&wire.start) && valid_node(&wire.end));
        self.labels.retain(|label| valid_node(&label.at));
        self.bus_entries.retain(|entry| valid_node(&entry.node));
        self.no_connect.retain(|pin| valid_pins.contains(pin));
    }

    pub fn add_wire(&mut self, wire: WirePath) -> Result<(), WiringError> {
        if wire.id.trim().is_empty() {
            return Err(WiringError::EmptyId);
        }
        if self.wires.iter().any(|item| item.id == wire.id) {
            return Err(WiringError::DuplicateWire(wire.id));
        }
        if wire.vertices.len() < 2
            || wire.vertices.iter().any(|point| !point.is_finite())
            || wire.vertices.windows(2).any(|pair| {
                pair[0] == pair[1] || (pair[0].x != pair[1].x && pair[0].y != pair[1].y)
            })
        {
            return Err(WiringError::InvalidRoute(wire.id));
        }
        for node in [&wire.start, &wire.end] {
            if matches!(node, WireNode::Junction(id) if id.trim().is_empty()) {
                return Err(WiringError::InvalidRoute(wire.id));
            }
            if let WireNode::Pin { component, pin } = node {
                if self.no_connect.contains(&(component.clone(), pin.clone())) {
                    return Err(WiringError::NoConnectAlreadyWired(
                        component.clone(),
                        pin.clone(),
                    ));
                }
            }
        }
        self.wires.push(wire);
        Ok(())
    }

    pub fn add_label(&mut self, label: NetLabel) -> Result<(), WiringError> {
        if label.id.trim().is_empty() {
            return Err(WiringError::EmptyId);
        }
        if label.name.trim().is_empty() && !label.ground {
            return Err(WiringError::EmptyNetName);
        }
        if self.labels.iter().any(|item| item.id == label.id) {
            return Err(WiringError::DuplicateLabel(label.id));
        }
        if let WireNode::Pin { component, pin } = &label.at {
            if self.no_connect.contains(&(component.clone(), pin.clone())) {
                return Err(WiringError::NoConnectAlreadyWired(
                    component.clone(),
                    pin.clone(),
                ));
            }
        }
        self.labels.push(label);
        Ok(())
    }

    pub fn add_bus(&mut self, bus: BusPath) -> Result<(), WiringError> {
        if bus.id.trim().is_empty() {
            return Err(WiringError::EmptyId);
        }
        if self.buses.iter().any(|item| item.id == bus.id) {
            return Err(WiringError::DuplicateBus(bus.id));
        }
        if bus.name.trim().is_empty()
            || bus.members.is_empty()
            || !bus.start.is_finite()
            || !bus.end.is_finite()
        {
            return Err(WiringError::InvalidBus(bus.id));
        }
        let mut members = BTreeSet::new();
        if bus
            .members
            .iter()
            .any(|member| member.trim().is_empty() || !members.insert(member))
        {
            return Err(WiringError::InvalidBus(bus.id));
        }
        self.buses.push(bus);
        Ok(())
    }

    pub fn add_bus_entry(&mut self, entry: BusEntry) -> Result<(), WiringError> {
        if entry.id.trim().is_empty() {
            return Err(WiringError::EmptyId);
        }
        if self.bus_entries.iter().any(|item| item.id == entry.id) {
            return Err(WiringError::DuplicateBusEntry(entry.id));
        }
        let Some(bus) = self.buses.iter().find(|bus| bus.id == entry.bus) else {
            return Err(WiringError::UnknownBus(entry.bus));
        };
        if entry.member.trim().is_empty() || !entry.at.is_finite() {
            return Err(WiringError::InvalidBusMember(entry.member));
        }
        if !bus.members.iter().any(|member| member == &entry.member) {
            return Err(WiringError::InvalidBusMember(entry.member));
        }
        if let WireNode::Pin { component, pin } = &entry.node {
            if self.no_connect.contains(&(component.clone(), pin.clone())) {
                return Err(WiringError::NoConnectAlreadyWired(
                    component.clone(),
                    pin.clone(),
                ));
            }
        }
        self.bus_entries.push(entry);
        Ok(())
    }

    pub fn mark_no_connect(
        &mut self,
        component: ComponentId,
        pin: PinId,
    ) -> Result<(), WiringError> {
        if self.wires.iter().any(|wire| {
            [&wire.start, &wire.end].iter().any(|node|
            matches!(node, WireNode::Pin { component: c, pin: p } if c == &component && p == &pin))
        }) {
            return Err(WiringError::NoConnectAlreadyWired(component, pin));
        }
        self.no_connect.insert((component, pin));
        Ok(())
    }

    /// Convert this graph to the authoritative model-level connectivity input.
    /// Bus strokes remain presentation metadata until individual bus entries
    /// are expanded into ordinary pin wires.
    pub fn to_sheet(&self, model: &Model) -> Sheet {
        let mut sheet = Sheet {
            model: model.clone(),
            ..Sheet::default()
        };
        let mut split_points: Vec<Vec<Vec<Point>>> = self
            .wires
            .iter()
            .map(|wire| {
                wire.vertices
                    .windows(2)
                    .map(|pair| vec![pair[0], pair[1]])
                    .collect()
            })
            .collect();
        for left in 0..self.wires.len() {
            for right in left..self.wires.len() {
                for (left_segment, left_pair) in self.wires[left].vertices.windows(2).enumerate() {
                    for (right_segment, right_pair) in
                        self.wires[right].vertices.windows(2).enumerate()
                    {
                        if left == right && left_segment >= right_segment {
                            continue;
                        }
                        for point in segment_intersections(
                            left_pair[0],
                            left_pair[1],
                            right_pair[0],
                            right_pair[1],
                        ) {
                            split_points[left][left_segment].push(point);
                            split_points[right][right_segment].push(point);
                        }
                    }
                }
            }
        }
        for (index, wire) in self.wires.iter().enumerate() {
            let mut path_nodes: Vec<(Point, String)> = Vec::new();
            for (segment, mut points) in split_points[index].clone().into_iter().enumerate() {
                let start = wire.vertices[segment];
                points.sort_by(|a, b| {
                    distance_along(start, *a).total_cmp(&distance_along(start, *b))
                });
                points.dedup_by(|a, b| same_point(*a, *b));
                for point in points {
                    if path_nodes
                        .last()
                        .is_none_or(|last| !same_point(last.0, point))
                    {
                        path_nodes.push((point, junction_at(point)));
                    }
                }
            }
            for pair in path_nodes.windows(2) {
                sheet.wires.push(Wire(
                    Endpoint::from(Terminal::Junction(pair[0].1.clone())),
                    Endpoint::from(Terminal::Junction(pair[1].1.clone())),
                ));
            }
            if let Some((_, first)) = path_nodes.first() {
                sheet.wires.push(Wire(
                    wire.start.endpoint(),
                    Endpoint::from(Terminal::Junction(first.clone())),
                ));
            }
            if let Some((_, last)) = path_nodes.last() {
                sheet.wires.push(Wire(
                    Endpoint::from(Terminal::Junction(last.clone())),
                    wire.end.endpoint(),
                ));
            }
            for (_, id) in path_nodes {
                sheet.junctions.insert(id);
            }
        }
        let mut groups: BTreeMap<(bool, String), LabelGroup> = BTreeMap::new();
        for label in &self.labels {
            let key = (label.global, label.name.clone());
            let group = groups
                .entry(key)
                .or_insert_with(|| (Vec::new(), None, false, None));
            group.0.push(label.at.endpoint());
            group.2 |= label.ground;
            if group.1.is_none() && !label.name.is_empty() {
                group.1 = Some(label.name.clone());
            }
            if group.3.is_none() {
                group.3 = Some(label.id.clone());
            }
        }
        for entry in &self.bus_entries {
            let group = groups
                .entry((false, entry.member.clone()))
                .or_insert_with(|| (Vec::new(), Some(entry.member.clone()), false, None));
            group.0.push(entry.node.endpoint());
        }
        for ((_, name), (endpoints, display_name, ground, declared_id)) in groups {
            let mut id = declared_id.unwrap_or_else(|| format!("bus-member:{name}"));
            let base = id.clone();
            let mut suffix = 2;
            while sheet.nets.contains_key(&id) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            sheet.nets.insert(
                id,
                NetDeclaration {
                    endpoints,
                    name: display_name,
                    ground,
                    ..NetDeclaration::default()
                },
            );
        }
        sheet
    }
}

/// `(endpoints, display_name, ground, declared_id)` accumulated per net group.
type LabelGroup = (Vec<Endpoint>, Option<String>, bool, Option<String>);

fn same_point(a: Point, b: Point) -> bool {
    a.x == b.x && a.y == b.y
}
fn distance_along(start: Point, point: Point) -> f32 {
    (point.x - start.x).abs() + (point.y - start.y).abs()
}
fn junction_at(point: Point) -> String {
    let x = if point.x == 0.0 { 0.0 } else { point.x };
    let y = if point.y == 0.0 { 0.0 } else { point.y };
    format!("auto:{:08x}:{:08x}", x.to_bits(), y.to_bits())
}
fn segment_intersections(a: Point, b: Point, c: Point, d: Point) -> Vec<Point> {
    let ab_horizontal = a.y == b.y;
    let cd_horizontal = c.y == d.y;
    if ab_horizontal == cd_horizontal {
        if ab_horizontal && a.y == c.y {
            let low = a.x.min(b.x).max(c.x.min(d.x));
            let high = a.x.max(b.x).min(c.x.max(d.x));
            return if low <= high {
                vec![Point::new(low, a.y), Point::new(high, a.y)]
            } else {
                Vec::new()
            };
        }
        if !ab_horizontal && a.x == c.x {
            let low = a.y.min(b.y).max(c.y.min(d.y));
            let high = a.y.max(b.y).min(c.y.max(d.y));
            return if low <= high {
                vec![Point::new(a.x, low), Point::new(a.x, high)]
            } else {
                Vec::new()
            };
        }
        return Vec::new();
    }
    let (h1, h2, v1, v2) = if ab_horizontal {
        (a, b, c, d)
    } else {
        (c, d, a, b)
    };
    let point = Point::new(v1.x, h1.y);
    let within = |value: f32, first: f32, second: f32| {
        value >= first.min(second) && value <= first.max(second)
    };
    if within(point.x, h1.x, h2.x) && within(point.y, v1.y, v2.y) {
        vec![point]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use neocicu_model::netlist::{
        Design, Endpoint, EndpointProblem, ErrorKind, NetClass, NetId, NetlistError, Scoped,
        Terminal,
    };
    use neocicu_model::{Component, ComponentId, ComponentKind, Model, Pin, PinId, PinKind};

    use super::*;

    // ---- fixtures -------------------------------------------------------

    fn pin_node(component: &str, pin: &str) -> WireNode {
        WireNode::Pin {
            component: component.into(),
            pin: pin.into(),
        }
    }

    fn resistor(id: &str) -> Component {
        Component::new(id, ComponentKind::Resistor, "1k")
            .with_pin(Pin::new("1", PinKind::Passive))
            .with_pin(Pin::new("2", PinKind::Passive))
    }

    fn two_resistor_model() -> Model {
        let mut model = Model::new("test");
        model.add(resistor("R1"));
        model.add(resistor("R2"));
        model
    }

    fn wire(id: &str, start: WireNode, end: WireNode, vertices: Vec<Point>) -> WirePath {
        WirePath {
            id: id.into(),
            start,
            end,
            vertices,
        }
    }

    /// Horizontal unit wire between two pins of `component`, for validation tests.
    fn self_wire(id: &str, component: &str) -> WirePath {
        wire(
            id,
            pin_node(component, "1"),
            pin_node(component, "2"),
            vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
        )
    }

    fn label(id: &str, name: &str, at: WireNode) -> NetLabel {
        NetLabel {
            id: id.into(),
            name: name.into(),
            at,
            global: false,
            ground: false,
        }
    }

    fn bus(id: &str, name: &str, members: &[&str]) -> BusPath {
        BusPath {
            id: id.into(),
            name: name.into(),
            start: Point::new(0.0, 0.0),
            end: Point::new(10.0, 0.0),
            members: members.iter().map(|member| (*member).into()).collect(),
        }
    }

    fn bus_entry(id: &str, bus: &str, member: &str, node: WireNode) -> BusEntry {
        BusEntry {
            id: id.into(),
            bus: bus.into(),
            member: member.into(),
            at: Point::new(5.0, 0.0),
            node,
        }
    }

    fn net_snapshot(
        graph: &WiringGraph,
        model: &Model,
    ) -> Result<Vec<(NetId, Vec<Terminal>)>, NetlistError> {
        let sheet = graph.to_sheet(model);
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let flat = design.flatten("root")?;
        Ok(flat
            .nets()
            .iter()
            .map(|(id, net)| {
                (
                    id.clone(),
                    net.nodes
                        .iter()
                        .map(|node| node.local.clone())
                        .collect::<Vec<_>>(),
                )
            })
            .collect())
    }

    fn flatten_ok(graph: &WiringGraph, model: &Model) -> Result<(), NetlistError> {
        let sheet = graph.to_sheet(model);
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        design.flatten("root").map(|_| ())
    }

    fn same_net(graph: &WiringGraph, model: &Model, a: (&str, &str), b: (&str, &str)) -> bool {
        let sheet = graph.to_sheet(model);
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let Ok(flat) = design.flatten("root") else {
            return false;
        };
        let net = |component: &str, pin: &str| {
            flat.net_for_pin(
                &Scoped {
                    path: vec![],
                    local: ComponentId::from(component),
                },
                &PinId::new(pin),
            )
            .cloned()
        };
        net(a.0, a.1).is_some() && net(a.0, a.1) == net(b.0, b.1)
    }

    fn is_unconnected(graph: &WiringGraph, model: &Model, component: &str, pin: &str) -> bool {
        let sheet = graph.to_sheet(model);
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let Ok(flat) = design.flatten("root") else {
            return false;
        };
        flat.net_for_pin(
            &Scoped {
                path: vec![],
                local: ComponentId::from(component),
            },
            &PinId::new(pin),
        )
        .is_none()
    }

    // ---- wire construction validation -----------------------------------

    #[test]
    fn add_wire_rejects_empty_id() {
        let mut graph = WiringGraph::default();
        assert_eq!(
            graph.add_wire(self_wire("", "R1")),
            Err(WiringError::EmptyId)
        );
        assert_eq!(
            graph.add_wire(self_wire("   ", "R1")),
            Err(WiringError::EmptyId)
        );
        assert!(graph.wires.is_empty(), "rejected wire must not be stored");
    }

    #[test]
    fn add_wire_rejects_duplicate_id_with_exact_matching() {
        let mut graph = WiringGraph::default();
        graph.add_wire(self_wire("w1", "R1")).unwrap();
        assert_eq!(
            graph.add_wire(self_wire("w1", "R2")),
            Err(WiringError::DuplicateWire("w1".into()))
        );
        // A distinct id that merely differs by surrounding whitespace is not normalized.
        graph.add_wire(self_wire("w1 ", "R2")).unwrap();
        assert_eq!(graph.wires.len(), 2);
    }

    #[test]
    fn add_wire_rejects_invalid_routes() {
        let start = pin_node("R1", "1");
        let end = pin_node("R1", "2");
        let mut graph = WiringGraph::default();

        // fewer than two vertices
        assert_eq!(
            graph.add_wire(wire("a", start.clone(), end.clone(), vec![])),
            Err(WiringError::InvalidRoute("a".into()))
        );
        assert_eq!(
            graph.add_wire(wire(
                "b",
                start.clone(),
                end.clone(),
                vec![Point::new(0.0, 0.0)]
            )),
            Err(WiringError::InvalidRoute("b".into()))
        );

        // non-finite coordinates
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                graph.add_wire(wire(
                    "c",
                    start.clone(),
                    end.clone(),
                    vec![Point::new(0.0, 0.0), Point::new(bad, 0.0)]
                )),
                Err(WiringError::InvalidRoute("c".into())),
                "non-finite coordinate {bad} must be rejected"
            );
            assert_eq!(
                graph.add_wire(wire(
                    "c",
                    start.clone(),
                    end.clone(),
                    vec![Point::new(0.0, bad), Point::new(1.0, bad)]
                )),
                Err(WiringError::InvalidRoute("c".into()))
            );
        }

        // consecutive duplicate vertices
        assert_eq!(
            graph.add_wire(wire(
                "d",
                start.clone(),
                end.clone(),
                vec![
                    Point::new(0.0, 0.0),
                    Point::new(0.0, 0.0),
                    Point::new(1.0, 0.0)
                ]
            )),
            Err(WiringError::InvalidRoute("d".into()))
        );
        assert_eq!(
            graph.add_wire(wire(
                "d",
                start.clone(),
                end.clone(),
                vec![
                    Point::new(0.0, 0.0),
                    Point::new(1.0, 0.0),
                    Point::new(1.0, 0.0)
                ]
            )),
            Err(WiringError::InvalidRoute("d".into()))
        );

        // diagonal consecutive segment: routes must be orthogonal
        assert_eq!(
            graph.add_wire(wire(
                "e",
                start.clone(),
                end.clone(),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 1.0)]
            )),
            Err(WiringError::InvalidRoute("e".into()))
        );

        // blank junction ids
        for blank in ["", "  "] {
            assert_eq!(
                graph.add_wire(wire(
                    "f",
                    start.clone(),
                    WireNode::Junction(blank.into()),
                    vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)]
                )),
                Err(WiringError::InvalidRoute("f".into()))
            );
            assert_eq!(
                graph.add_wire(wire(
                    "f",
                    WireNode::Junction(blank.into()),
                    end.clone(),
                    vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)]
                )),
                Err(WiringError::InvalidRoute("f".into()))
            );
        }

        assert!(graph.wires.is_empty(), "rejected wires must not be stored");
    }

    #[test]
    fn add_wire_accepts_orthogonal_multi_segment_routes() {
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R2", "1"),
                vec![
                    Point::new(0.0, 0.0),
                    Point::new(5.0, 0.0),
                    Point::new(5.0, 5.0),
                    Point::new(10.0, 5.0),
                ],
            ))
            .unwrap();
        assert_eq!(graph.wires.len(), 1);
    }

    #[test]
    fn add_wire_rejects_pin_already_marked_no_connect() {
        let mut graph = WiringGraph::default();
        graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .unwrap();
        // no-connect pin at either end
        assert_eq!(
            graph.add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)]
            )),
            Err(WiringError::NoConnectAlreadyWired(
                ComponentId::from("R1"),
                PinId::new("1")
            ))
        );
        assert_eq!(
            graph.add_wire(wire(
                "w",
                pin_node("R1", "2"),
                pin_node("R1", "1"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)]
            )),
            Err(WiringError::NoConnectAlreadyWired(
                ComponentId::from("R1"),
                PinId::new("1")
            ))
        );
        assert!(graph.wires.is_empty());
    }

    #[test]
    fn add_wire_does_not_check_pin_references_against_model() {
        // `add_wire` accepts unknown components/pins; net extraction rejects them.
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R1", "nope"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        match flatten_ok(&graph, &model) {
            Err(NetlistError {
                kind:
                    ErrorKind::InvalidEndpoint {
                        problem: EndpointProblem::UnknownPin,
                        ..
                    },
                ..
            }) => {}
            other => panic!("expected UnknownPin, got {other:?}"),
        }

        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("NOPE", "1"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        match flatten_ok(&graph, &model) {
            Err(NetlistError {
                kind:
                    ErrorKind::InvalidEndpoint {
                        problem: EndpointProblem::UnknownComponent,
                        ..
                    },
                ..
            }) => {}
            other => panic!("expected UnknownComponent, got {other:?}"),
        }
    }

    // ---- wire -> sheet conversion ---------------------------------------

    #[test]
    fn pin_to_pin_wire_connects_via_auto_junction() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R2", "1"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        let sheet = graph.to_sheet(&model);

        // one orthogonal segment split into: auto-junction <-> auto-junction,
        // pin -> first junction, last junction -> pin
        assert_eq!(sheet.wires.len(), 3);
        assert!(sheet.wires.contains(&Wire(
            Endpoint::pin("R1", "1"),
            Endpoint::from(Terminal::Junction("auto:00000000:00000000".into()))
        )));
        assert!(sheet.wires.contains(&Wire(
            Endpoint::from(Terminal::Junction("auto:3f800000:00000000".into())),
            Endpoint::pin("R2", "1")
        )));
        assert!(sheet.wires.contains(&Wire(
            Endpoint::from(Terminal::Junction("auto:00000000:00000000".into())),
            Endpoint::from(Terminal::Junction("auto:3f800000:00000000".into())),
        )));
        assert!(sheet.junctions.contains("auto:00000000:00000000"));
        assert!(sheet.junctions.contains("auto:3f800000:00000000"));
        assert!(sheet.junctions.iter().all(|id| id.starts_with("auto:")));

        assert!(same_net(&graph, &model, ("R1", "1"), ("R2", "1")));
        // unconnected pins stay separate / unconnected
        assert!(!same_net(&graph, &model, ("R1", "1"), ("R1", "2")));
        assert!(is_unconnected(&graph, &model, "R1", "2"));
    }

    #[test]
    fn multi_segment_route_splits_at_every_corner() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R2", "1"),
                vec![
                    Point::new(0.0, 0.0),
                    Point::new(10.0, 0.0),
                    Point::new(10.0, 5.0),
                ],
            ))
            .unwrap();
        let sheet = graph.to_sheet(&model);

        // junctions at both vertices of each orthogonal segment + corner
        assert!(sheet.junctions.contains("auto:00000000:00000000")); // (0,0)
        assert!(sheet.junctions.contains("auto:41200000:00000000")); // (10,0)
        assert!(sheet.junctions.contains("auto:41200000:40a00000")); // (10,5)
        assert_eq!(sheet.junctions.len(), 3);
        // 2 segment wires + 2 pin hookups
        assert_eq!(sheet.wires.len(), 4);
        assert!(same_net(&graph, &model, ("R1", "1"), ("R2", "1")));
    }

    #[test]
    fn electrical_identity_is_by_id_not_pixel_overlap() {
        let model = two_resistor_model();

        // Wire geometry passes exactly over a pin it does not name -> no connection.
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "2"),
                pin_node("R2", "2"),
                vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)],
            ))
            .unwrap();
        assert!(
            is_unconnected(&graph, &model, "R1", "1"),
            "pin not named as endpoint must not connect"
        );
        assert!(same_net(&graph, &model, ("R1", "2"), ("R2", "2")));

        // Wire vertices need not match the named pin's scene location; the pin id is what connects.
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R2", "1"),
                vec![Point::new(100.0, 100.0), Point::new(200.0, 100.0)],
            ))
            .unwrap();
        assert!(same_net(&graph, &model, ("R1", "1"), ("R2", "1")));

        // Two wires at the same pin share that pin node and merge, even if not geometrically adjacent.
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "a",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "b",
                pin_node("R1", "1"),
                pin_node("R2", "1"),
                vec![Point::new(50.0, 50.0), Point::new(60.0, 50.0)],
            ))
            .unwrap();
        assert!(
            same_net(&graph, &model, ("R1", "2"), ("R2", "1")),
            "both wires hang off the shared pin"
        );
    }

    // ---- geometric auto-junctioning -------------------------------------

    #[test]
    fn crossing_wires_are_auto_junctioned() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        // horizontal wire pinned R1.1->R1.2 crossing vertical wire pinned R2.1->R2.2; no shared endpoint
        graph
            .add_wire(wire(
                "h",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 5.0), Point::new(10.0, 5.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "v",
                pin_node("R2", "1"),
                pin_node("R2", "2"),
                vec![Point::new(5.0, 0.0), Point::new(5.0, 10.0)],
            ))
            .unwrap();

        assert!(
            same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "crossing wires connect"
        );
        let sheet = graph.to_sheet(&model);
        assert!(
            sheet.junctions.contains("auto:40a00000:40a00000"),
            "shared crossing junction (5,5)"
        );
        // horizontal wire split at crossing + 2 pin hookups; vertical likewise
        assert!(sheet.wires.len() >= 6);
    }

    #[test]
    fn t_junction_and_endpoint_touch_connect() {
        let model = two_resistor_model();

        // vertical wire ending on the middle of a horizontal wire
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "h",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 5.0), Point::new(10.0, 5.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "v",
                pin_node("R2", "1"),
                pin_node("R2", "2"),
                vec![Point::new(5.0, 0.0), Point::new(5.0, 5.0)],
            ))
            .unwrap();
        assert!(
            same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "T-junction connects"
        );

        // endpoint touching another wire's endpoint
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "a",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "b",
                pin_node("R2", "1"),
                pin_node("R2", "2"),
                vec![Point::new(10.0, 0.0), Point::new(10.0, 10.0)],
            ))
            .unwrap();
        assert!(
            same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "endpoint-to-endpoint touch connects"
        );
    }

    #[test]
    fn collinear_overlap_connects_at_shared_span() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "a",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "b",
                pin_node("R2", "1"),
                pin_node("R2", "2"),
                vec![Point::new(5.0, 0.0), Point::new(15.0, 0.0)],
            ))
            .unwrap();
        assert!(
            same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "overlapping collinear wires connect"
        );
    }

    #[test]
    fn disjoint_wires_stay_separate() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "a",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "b",
                pin_node("R2", "1"),
                pin_node("R2", "2"),
                vec![Point::new(0.0, 1.0), Point::new(10.0, 1.0)],
            ))
            .unwrap();
        assert!(
            !same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "parallel wires 1mm apart must not connect"
        );
    }

    // ---- named junctions -------------------------------------------------

    #[test]
    fn named_junction_nodes_share_connectivity_at_sheet_level() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "a",
                pin_node("R1", "1"),
                WireNode::Junction("J1".into()),
                vec![Point::new(0.0, 0.0), Point::new(5.0, 0.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "b",
                WireNode::Junction("J1".into()),
                pin_node("R2", "1"),
                vec![Point::new(5.0, 0.0), Point::new(10.0, 0.0)],
            ))
            .unwrap();

        let sheet = graph.to_sheet(&model);
        // both wires reference the same named junction terminal
        let junction_wire =
            |e: &Endpoint| matches!(e, Endpoint::Local(Terminal::Junction(id)) if id == "J1");
        assert_eq!(
            sheet
                .wires
                .iter()
                .filter(|Wire(a, b)| junction_wire(a) || junction_wire(b))
                .count(),
            2
        );
        // ...and geometric coincidence at (5,0) also splits the wires at the same auto junction
        assert!(sheet.junctions.contains("auto:40a00000:00000000"));
    }

    #[test]
    fn named_junctions_are_not_declared_in_sheet_so_net_extraction_fails() {
        // DOCUMENTED LIMIT: `to_sheet` only inserts generated `auto:*` junctions
        // into `sheet.junctions`; explicit `WireNode::Junction(id)` references are
        // not declared, so model net extraction rejects them as UnknownJunction.
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "a",
                pin_node("R1", "1"),
                WireNode::Junction("J1".into()),
                vec![Point::new(0.0, 0.0), Point::new(5.0, 0.0)],
            ))
            .unwrap();
        graph
            .add_wire(wire(
                "b",
                WireNode::Junction("J1".into()),
                pin_node("R2", "1"),
                vec![Point::new(5.0, 0.0), Point::new(10.0, 0.0)],
            ))
            .unwrap();

        let sheet = graph.to_sheet(&model);
        assert!(
            !sheet.junctions.contains("J1"),
            "named junction is not declared"
        );
        match flatten_ok(&graph, &model) {
            Err(NetlistError {
                kind:
                    ErrorKind::InvalidEndpoint {
                        problem: EndpointProblem::UnknownJunction,
                        ..
                    },
                ..
            }) => {}
            other => panic!("expected UnknownJunction, got {other:?}"),
        }
    }

    // ---- net extraction --------------------------------------------------

    #[test]
    fn pin_to_pin_wire_yields_single_implicit_net() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R2", "1"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();

        let nets = net_snapshot(&graph, &model).unwrap();
        // one net containing both pins (+ auto junctions); unconnected pins absent
        let merged = nets.iter().find(|(_, nodes)| {
            nodes.contains(&Terminal::Pin {
                component: ComponentId::from("R1"),
                pin: PinId::new("1"),
            }) && nodes.contains(&Terminal::Pin {
                component: ComponentId::from("R2"),
                pin: PinId::new("1"),
            })
        });
        assert!(merged.is_some(), "wired pins share one net: {nets:?}");
        // implicit (no label) nets are NetId::Implicit with no name; unconnected pins form no net
        assert!(matches!(merged.unwrap().0, NetId::Implicit(_)));
        assert!(
            !nets.iter().any(|(_, nodes)| nodes.contains(&Terminal::Pin {
                component: ComponentId::from("R1"),
                pin: PinId::new("2")
            })),
            "unconnected pin forms no net"
        );
    }

    #[test]
    fn chain_of_wires_is_transitively_one_net() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "a",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)],
            ))
            .unwrap();
        // connect R1.2 to R2.1 by touching the first wire's endpoint... use shared geometry
        graph
            .add_wire(wire(
                "b",
                pin_node("R1", "2"),
                pin_node("R2", "1"),
                vec![Point::new(10.0, 0.0), Point::new(20.0, 0.0)],
            ))
            .unwrap();
        assert!(
            same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "R1.1 -> R1.2 -> R2.1 transitive chain"
        );
    }

    // ---- net labels ------------------------------------------------------

    #[test]
    fn add_label_validation() {
        let mut graph = WiringGraph::default();
        assert_eq!(
            graph.add_label(label("", "X", pin_node("R1", "1"))),
            Err(WiringError::EmptyId)
        );
        assert_eq!(
            graph.add_label(label("  ", "X", pin_node("R1", "1"))),
            Err(WiringError::EmptyId)
        );
        assert_eq!(
            graph.add_label(label("a", "", pin_node("R1", "1"))),
            Err(WiringError::EmptyNetName)
        );
        assert_eq!(
            graph.add_label(label("a", "   ", pin_node("R1", "1"))),
            Err(WiringError::EmptyNetName)
        );
        graph
            .add_label(label("a", "X", pin_node("R1", "1")))
            .unwrap();
        assert_eq!(
            graph.add_label(label("a", "Y", pin_node("R1", "1"))),
            Err(WiringError::DuplicateLabel("a".into()))
        );
        assert_eq!(graph.labels.len(), 1);
    }

    #[test]
    fn ground_labels_may_have_empty_name() {
        let mut graph = WiringGraph::default();
        graph
            .add_label(NetLabel {
                ground: true,
                ..label("g", "", pin_node("R1", "1"))
            })
            .unwrap();
        assert_eq!(graph.labels.len(), 1);
    }

    #[test]
    fn add_label_rejects_pin_already_marked_no_connect() {
        let mut graph = WiringGraph::default();
        graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .unwrap();
        assert_eq!(
            graph.add_label(label("l", "X", pin_node("R1", "1"))),
            Err(WiringError::NoConnectAlreadyWired(
                ComponentId::from("R1"),
                PinId::new("1")
            ))
        );
        assert!(graph.labels.is_empty());
    }

    #[test]
    fn same_named_labels_are_grouped_into_one_net() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_label(label("first", "CLK", pin_node("R1", "1")))
            .unwrap();
        graph
            .add_label(label("second", "CLK", pin_node("R2", "1")))
            .unwrap();

        let sheet = graph.to_sheet(&model);
        assert_eq!(sheet.nets.len(), 1);
        let (id, net) = sheet.nets.iter().next().unwrap();
        assert_eq!(id, "first", "first-seen label id names the declaration");
        assert_eq!(net.name.as_deref(), Some("CLK"));
        assert_eq!(
            net.endpoints,
            vec![Endpoint::pin("R1", "1"), Endpoint::pin("R2", "1")]
        );
        assert!(!net.ground);
        assert!(
            same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "same-named labels connect without a drawn wire"
        );

        // net extraction: explicit id + display name
        let nets = net_snapshot(&graph, &model).unwrap();
        let (net_id, _) = nets
            .iter()
            .find(|(_, nodes)| nodes.len() >= 2)
            .expect("merged net");
        assert_eq!(
            net_id,
            &NetId::Explicit(Scoped {
                path: vec![],
                local: "first".into()
            })
        );
    }

    #[test]
    fn label_matching_is_case_sensitive_and_not_trimmed() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_label(label("a", "clk", pin_node("R1", "1")))
            .unwrap();
        graph
            .add_label(label("b", "CLK", pin_node("R2", "1")))
            .unwrap();
        assert!(
            !same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "case differs -> distinct nets"
        );
        assert_eq!(graph.to_sheet(&model).nets.len(), 2);

        let mut graph = WiringGraph::default();
        graph
            .add_label(label("a", "CLK", pin_node("R1", "1")))
            .unwrap();
        graph
            .add_label(label("b", "CLK ", pin_node("R2", "1")))
            .unwrap(); // trailing space
        assert!(
            !same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "name not normalized before grouping"
        );
        // ...but a whitespace-only name is rejected outright for non-ground labels
    }

    #[test]
    fn global_flag_separates_groups_within_a_sheet() {
        // NOTE: `global` is only part of the grouping key inside one sheet;
        // `to_sheet` emits one sheet and model extraction has no cross-sheet
        // global-label mechanism in this path. Global and local labels with the
        // same name are NOT connected to each other.
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_label(NetLabel {
                global: true,
                ..label("a", "X", pin_node("R1", "1"))
            })
            .unwrap();
        graph
            .add_label(NetLabel {
                global: false,
                ..label("b", "X", pin_node("R2", "1"))
            })
            .unwrap();
        assert!(!same_net(&graph, &model, ("R1", "1"), ("R2", "1")));
        assert_eq!(graph.to_sheet(&model).nets.len(), 2);

        // two global labels with the same name on the same sheet DO connect
        let mut graph = WiringGraph::default();
        graph
            .add_label(NetLabel {
                global: true,
                ..label("a", "X", pin_node("R1", "1"))
            })
            .unwrap();
        graph
            .add_label(NetLabel {
                global: true,
                ..label("b", "X", pin_node("R2", "1"))
            })
            .unwrap();
        assert!(same_net(&graph, &model, ("R1", "1"), ("R2", "1")));
        assert_eq!(graph.to_sheet(&model).nets.len(), 1);
    }

    // ---- ground ----------------------------------------------------------

    #[test]
    fn ground_labels_create_ground_net() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R1", "2"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        graph
            .add_label(NetLabel {
                ground: true,
                ..label("gnd", "GND", pin_node("R1", "1"))
            })
            .unwrap();

        // `to_sheet`: ground declaration on the merged net
        let sheet = graph.to_sheet(&model);
        assert!(sheet.nets.values().any(|net| net.ground));

        // model extraction: NetId::Ground, display name "0", Power class
        let sheet = graph.to_sheet(&model);
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let flat = design.flatten("root").unwrap();
        let ground = flat.nets().get(&NetId::Ground).expect("ground net");
        assert_eq!(ground.name.as_deref(), Some("0"));
        assert_eq!(ground.class, NetClass::Power);
        assert!(ground.nodes.iter().any(|n| n.local
            == Terminal::Pin {
                component: ComponentId::from("R1"),
                pin: PinId::new("1")
            }));
    }

    #[test]
    fn ground_is_opt_in_name_does_not_ground() {
        // A label named GND / 0 without `ground: true` is an ordinary named net,
        // and (from model semantics) naming a signal GND does not create ground.
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_label(label("g", "GND", pin_node("R1", "1")))
            .unwrap();
        let sheet = graph.to_sheet(&model);
        assert!(sheet.nets.values().all(|net| !net.ground));
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let flat = design.flatten("root").unwrap();
        assert!(!flat.nets().contains_key(&NetId::Ground));
        assert!(flat
            .nets()
            .values()
            .any(|net| net.name.as_deref() == Some("GND")));
    }

    #[test]
    fn multiple_ground_labels_merge_into_one_ground_net() {
        // separate sheet-level ground declarations (distinct keys) still merge to NetId::Ground
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_label(NetLabel {
                ground: true,
                ..label("g1", "GND", pin_node("R1", "1"))
            })
            .unwrap();
        graph
            .add_label(NetLabel {
                ground: true,
                ..label("g2", "", pin_node("R2", "1"))
            })
            .unwrap();
        let sheet = graph.to_sheet(&model);
        assert_eq!(
            sheet.nets.values().filter(|net| net.ground).count(),
            2,
            "distinct keys -> separate declarations"
        );
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let flat = design.flatten("root").unwrap();
        assert!(flat.nets().contains_key(&NetId::Ground));
        assert_eq!(
            flat.nets()
                .keys()
                .filter(|id| **id == NetId::Ground)
                .count(),
            1
        );
    }

    #[test]
    fn power_pins_mark_net_power_class() {
        // No dedicated power-symbol type in `wiring`; a net containing a
        // PinKind::PowerIn/PowerOut pin is NetClass::Power (ground is separate).
        let mut model = Model::new("t");
        model.add(
            Component::new("V1", ComponentKind::VoltageSource, "5")
                .with_pin(Pin::new("+", PinKind::PowerOut))
                .with_pin(Pin::new("-", PinKind::PowerIn)),
        );
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("V1", "+"),
                pin_node("V1", "-"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        let sheet = graph.to_sheet(&model);
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let flat = design.flatten("root").unwrap();
        assert!(flat.nets().values().any(|net| net.class == NetClass::Power));
        assert!(
            !flat.nets().contains_key(&NetId::Ground),
            "power pins alone are not ground"
        );

        // ordinary passive-only net is Signal
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                pin_node("R2", "1"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        let sheet = graph.to_sheet(&model);
        let mut design = Design::default();
        design.sheets.insert("root".into(), sheet);
        let flat = design.flatten("root").unwrap();
        assert!(flat
            .nets()
            .values()
            .all(|net| net.class == NetClass::Signal));
    }

    // ---- buses -----------------------------------------------------------

    #[test]
    fn add_bus_validation() {
        let mut graph = WiringGraph::default();
        assert_eq!(
            graph.add_bus(bus("", "DATA", &["D0"])),
            Err(WiringError::EmptyId)
        );
        assert_eq!(
            graph.add_bus(bus("  ", "DATA", &["D0"])),
            Err(WiringError::EmptyId)
        );
        assert_eq!(
            graph.add_bus(bus("b", "", &["D0"])),
            Err(WiringError::InvalidBus("b".into()))
        );
        assert_eq!(
            graph.add_bus(bus("b", "   ", &["D0"])),
            Err(WiringError::InvalidBus("b".into()))
        );
        assert_eq!(
            graph.add_bus(bus("b", "DATA", &[])),
            Err(WiringError::InvalidBus("b".into())),
            "empty members"
        );
        assert_eq!(
            graph.add_bus(bus("b", "DATA", &["D0", "D0"])),
            Err(WiringError::InvalidBus("b".into())),
            "duplicate member"
        );
        assert_eq!(
            graph.add_bus(bus("b", "DATA", &["D0", "  "])),
            Err(WiringError::InvalidBus("b".into())),
            "blank member"
        );
        let mut nonfinite = bus("b", "DATA", &["D0"]);
        nonfinite.start = Point::new(f32::NAN, 0.0);
        assert_eq!(
            graph.add_bus(nonfinite),
            Err(WiringError::InvalidBus("b".into()))
        );
        let mut nonfinite = bus("b", "DATA", &["D0"]);
        nonfinite.end = Point::new(0.0, f32::INFINITY);
        assert_eq!(
            graph.add_bus(nonfinite),
            Err(WiringError::InvalidBus("b".into()))
        );

        graph.add_bus(bus("b", "DATA", &["D0", "D1"])).unwrap();
        assert_eq!(
            graph.add_bus(bus("b", "OTHER", &["D0"])),
            Err(WiringError::DuplicateBus("b".into()))
        );
        assert_eq!(graph.buses.len(), 1);
    }

    #[test]
    fn add_bus_entry_validation() {
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b", "DATA", &["D0", "D1"])).unwrap();

        assert_eq!(
            graph.add_bus_entry(bus_entry("", "b", "D0", pin_node("R1", "1"))),
            Err(WiringError::EmptyId)
        );
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "nope", "D0", pin_node("R1", "1"))),
            Err(WiringError::UnknownBus("nope".into()))
        );
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "b", "", pin_node("R1", "1"))),
            Err(WiringError::InvalidBusMember("".into()))
        );
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "b", "  ", pin_node("R1", "1"))),
            Err(WiringError::InvalidBusMember("  ".into()))
        );
        // member matching is exact against declared members
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "b", "d0", pin_node("R1", "1"))),
            Err(WiringError::InvalidBusMember("d0".into())),
            "case-sensitive member"
        );
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "b", "D0 ", pin_node("R1", "1"))),
            Err(WiringError::InvalidBusMember("D0 ".into())),
            "not trimmed"
        );
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "b", "D2", pin_node("R1", "1"))),
            Err(WiringError::InvalidBusMember("D2".into())),
            "undeclared member"
        );
        let mut bad_at = bus_entry("e", "b", "D0", pin_node("R1", "1"));
        bad_at.at = Point::new(f32::NAN, 0.0);
        assert_eq!(
            graph.add_bus_entry(bad_at),
            Err(WiringError::InvalidBusMember("D0".into())),
            "non-finite at"
        );
        // blank member on bus itself cannot happen; bus entry member must match a real member

        graph
            .add_bus_entry(bus_entry("e", "b", "D0", pin_node("R1", "1")))
            .unwrap();
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "b", "D1", pin_node("R1", "1"))),
            Err(WiringError::DuplicateBusEntry("e".into()))
        );
        assert_eq!(graph.bus_entries.len(), 1);
    }

    #[test]
    fn add_bus_entry_rejects_pin_already_marked_no_connect() {
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b", "DATA", &["D0"])).unwrap();
        graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .unwrap();
        assert_eq!(
            graph.add_bus_entry(bus_entry("e", "b", "D0", pin_node("R1", "1"))),
            Err(WiringError::NoConnectAlreadyWired(
                ComponentId::from("R1"),
                PinId::new("1")
            ))
        );
    }

    #[test]
    fn bus_stroke_itself_is_presentation_only() {
        // DOCUMENTED: "Bus strokes remain presentation metadata until individual
        // bus entries are expanded into ordinary pin wires."
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b", "DATA", &["D0", "D1"])).unwrap();
        let sheet = graph.to_sheet(&model);
        assert!(sheet.wires.is_empty());
        assert!(sheet.nets.is_empty());
        assert!(sheet.junctions.is_empty());
    }

    #[test]
    fn bus_entries_expand_to_ordinary_member_nets() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b", "DATA", &["D0", "D1"])).unwrap();
        graph
            .add_bus_entry(bus_entry("e1", "b", "D0", pin_node("R1", "1")))
            .unwrap();
        graph
            .add_bus_entry(bus_entry("e2", "b", "D0", pin_node("R2", "1")))
            .unwrap();
        graph
            .add_bus_entry(bus_entry("e3", "b", "D1", pin_node("R1", "2")))
            .unwrap();

        let sheet = graph.to_sheet(&model);
        // no bus wires; one net per used member; bus name itself is not a net
        assert!(sheet.wires.is_empty());
        assert_eq!(sheet.nets.len(), 2);
        assert!(!sheet.nets.keys().any(|id| id == "DATA" || id == "b"));

        let d0 = &sheet.nets["bus-member:D0"];
        assert_eq!(
            d0.name.as_deref(),
            Some("D0"),
            "member name is the display name"
        );
        assert!(!d0.ground);
        assert_eq!(
            d0.endpoints,
            vec![Endpoint::pin("R1", "1"), Endpoint::pin("R2", "1")]
        );

        let d1 = &sheet.nets["bus-member:D1"];
        assert_eq!(d1.endpoints, vec![Endpoint::pin("R1", "2")]);

        // net extraction sees real member nets
        assert!(
            same_net(&graph, &model, ("R1", "1"), ("R2", "1")),
            "same bus member connects its ends"
        );
        assert!(
            !same_net(&graph, &model, ("R1", "1"), ("R1", "2")),
            "different members are distinct nets"
        );
        let nets = net_snapshot(&graph, &model).unwrap();
        assert!(nets.iter().any(|(id, _)| id
            == &NetId::Explicit(Scoped {
                path: vec![],
                local: "bus-member:D0".into()
            })));
    }

    #[test]
    fn bus_member_keying_ignores_bus_name_and_merges_with_same_named_label() {
        let model = two_resistor_model();
        // two buses sharing a member name share one member net (keyed by member, not bus)
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b1", "BUS1", &["D0"])).unwrap();
        graph.add_bus(bus("b2", "BUS2", &["D0"])).unwrap();
        graph
            .add_bus_entry(bus_entry("e1", "b1", "D0", pin_node("R1", "1")))
            .unwrap();
        graph
            .add_bus_entry(bus_entry("e2", "b2", "D0", pin_node("R2", "1")))
            .unwrap();
        assert_eq!(graph.to_sheet(&model).nets.len(), 1);
        assert!(same_net(&graph, &model, ("R1", "1"), ("R2", "1")));

        // a bus member merges with a net label of the same name
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b", "DATA", &["D0"])).unwrap();
        graph
            .add_bus_entry(bus_entry("e", "b", "D0", pin_node("R1", "1")))
            .unwrap();
        graph
            .add_label(label("lab", "D0", pin_node("R2", "1")))
            .unwrap();
        let sheet = graph.to_sheet(&model);
        assert_eq!(sheet.nets.len(), 1);
        assert_eq!(sheet.nets.values().next().unwrap().endpoints.len(), 2);
        assert!(same_net(&graph, &model, ("R1", "1"), ("R2", "1")));
    }

    // ---- no-connect ------------------------------------------------------

    #[test]
    fn mark_no_connect_is_idempotent_and_validates_nothing() {
        let mut graph = WiringGraph::default();
        graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .unwrap();
        graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .unwrap(); // idempotent
        assert_eq!(graph.no_connect.len(), 1);
        // unknown component/pin is accepted at this layer...
        graph
            .mark_no_connect(ComponentId::from("NOPE"), PinId::new("9"))
            .unwrap();
        assert_eq!(graph.no_connect.len(), 2);
    }

    #[test]
    fn mark_no_connect_rejects_already_wired_pin_but_not_labels_or_bus_entries() {
        // already wired -> error
        let mut graph = WiringGraph::default();
        graph.add_wire(self_wire("w", "R1")).unwrap();
        assert_eq!(
            graph.mark_no_connect(ComponentId::from("R1"), PinId::new("1")),
            Err(WiringError::NoConnectAlreadyWired(
                ComponentId::from("R1"),
                PinId::new("1")
            ))
        );
        // ...wired only at `start`/`end` pin nodes; junction wiring doesn't block it
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("R1", "1"),
                WireNode::Junction("J".into()),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        assert!(graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("2"))
            .is_ok());
        // ...unwired pin fine...
        assert!(
            graph
                .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
                .is_err(),
            "pin wired at start"
        );

        // DOCUMENTED ASYMMETRY: `mark_no_connect` only checks drawn wires; it does
        // not check existing labels or bus entries (those check `no_connect`, not vice versa).
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .add_label(label("l", "X", pin_node("R1", "1")))
            .unwrap();
        assert!(graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .is_ok());
        assert_eq!(
            graph.to_sheet(&model).nets.len(),
            1,
            "label still creates a net"
        );

        // bus entry on a pin, then mark no-connect on that pin -> still allowed
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b", "DATA", &["D0"])).unwrap();
        graph
            .add_bus_entry(bus_entry("e", "b", "D0", pin_node("R1", "1")))
            .unwrap();
        assert!(graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .is_ok());
        assert!(
            graph.to_sheet(&model).nets.contains_key("bus-member:D0"),
            "bus-member net still created"
        );
    }

    #[test]
    fn no_connect_does_not_alter_sheet_and_unwires_nothing() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .unwrap();
        let sheet = graph.to_sheet(&model);
        assert!(sheet.wires.is_empty());
        assert!(sheet.nets.is_empty());
        // no-connect pin is simply unconnected in extraction
        assert!(is_unconnected(&graph, &model, "R1", "1"));
    }

    #[test]
    fn no_connect_set_is_distinct_from_model_noconnect_pin_kind() {
        // schematic-level `no_connect` marks do NOT turn a pin into PinKind::NoConnect,
        // and model `PinKind::NoConnect` pins are a separate concept.
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph
            .mark_no_connect(ComponentId::from("R1"), PinId::new("1"))
            .unwrap();
        assert!(
            flatten_ok(&graph, &model).is_ok(),
            "schematic no-connect on a Passive pin is fine"
        );

        // model NoConnect-kind pin left unwired: fine
        let mut model = Model::new("t");
        model.add(
            Component::new("U1", ComponentKind::Other, "")
                .with_pin(Pin::new("nc", PinKind::NoConnect))
                .with_pin(Pin::new("a", PinKind::Passive)),
        );
        assert!(flatten_ok(&WiringGraph::default(), &model).is_ok());

        // model NoConnect-kind pin wired anywhere: net extraction fails outright
        let mut graph = WiringGraph::default();
        graph
            .add_wire(wire(
                "w",
                pin_node("U1", "nc"),
                pin_node("U1", "a"),
                vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
            ))
            .unwrap();
        match flatten_ok(&graph, &model) {
            Err(NetlistError {
                kind:
                    ErrorKind::InvalidEndpoint {
                        problem: EndpointProblem::NoConnectPin,
                        ..
                    },
                ..
            }) => {}
            other => panic!("expected NoConnectPin, got {other:?}"),
        }
    }

    // ---- sync_with_model -------------------------------------------------

    #[test]
    fn sync_with_model_prunes_invalid_references_but_keeps_junctions() {
        let mut model = Model::new("t");
        model.add(resistor("R1").with_pins(vec![Pin::new("1", PinKind::Passive)])); // only pin "1"

        let mut graph = WiringGraph::default();
        graph.wires.push(wire(
            "ok",
            pin_node("R1", "1"),
            pin_node("R1", "1"),
            vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
        ));
        graph.wires.push(wire(
            "bad-pin",
            pin_node("R1", "1"),
            pin_node("R1", "2"),
            vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
        ));
        graph.wires.push(wire(
            "bad-comp",
            pin_node("R1", "1"),
            pin_node("GONE", "1"),
            vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
        ));
        graph.wires.push(wire(
            "junction",
            pin_node("R1", "1"),
            WireNode::Junction("J".into()),
            vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
        ));
        graph.labels.push(label("good", "X", pin_node("R1", "1")));
        graph.labels.push(label("bad", "Y", pin_node("R1", "2")));
        graph
            .labels
            .push(label("jlabel", "Z", WireNode::Junction("J".into())));
        graph
            .no_connect
            .insert((ComponentId::from("R1"), PinId::new("1")));
        graph
            .no_connect
            .insert((ComponentId::from("R1"), PinId::new("9")));
        graph
            .no_connect
            .insert((ComponentId::from("GONE"), PinId::new("1")));

        graph.sync_with_model(&model);

        assert_eq!(
            graph
                .wires
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["ok", "junction"]
        );
        assert_eq!(
            graph
                .labels
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec!["good", "jlabel"]
        );
        assert_eq!(graph.no_connect.len(), 1);
        assert!(graph
            .no_connect
            .contains(&(ComponentId::from("R1"), PinId::new("1"))));
    }

    #[test]
    fn sync_with_model_prunes_invalid_bus_entries_but_not_buses() {
        let model = two_resistor_model();
        let mut graph = WiringGraph::default();
        graph.add_bus(bus("b", "DATA", &["D0"])).unwrap();
        graph
            .bus_entries
            .push(bus_entry("good", "b", "D0", pin_node("R1", "1")));
        graph
            .bus_entries
            .push(bus_entry("bad-pin", "b", "D0", pin_node("R1", "9")));
        graph.bus_entries.push(bus_entry(
            "bad-junction-ok",
            "b",
            "D0",
            WireNode::Junction("J".into()),
        ));

        graph.sync_with_model(&model);
        // bus strokes untouched; entries referencing unknown pins pruned; junction entries kept
        assert_eq!(graph.buses.len(), 1);
        assert_eq!(
            graph
                .bus_entries
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            vec!["good", "bad-junction-ok"]
        );
    }
}
