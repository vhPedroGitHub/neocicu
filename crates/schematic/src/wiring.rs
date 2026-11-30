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
        let valid_pins: BTreeSet<_> = model.components.iter().flat_map(|component| {
            component.pins.iter().map(move |pin| (component.id.clone(), pin.id.clone()))
        }).collect();
        let valid_node = |node: &WireNode| match node {
            WireNode::Pin { component, pin } => valid_pins.contains(&(component.clone(), pin.clone())),
            WireNode::Junction(_) => true,
        };
        self.wires.retain(|wire| valid_node(&wire.start) && valid_node(&wire.end));
        self.labels.retain(|label| valid_node(&label.at));
        self.bus_entries.retain(|entry| valid_node(&entry.node));
        self.no_connect.retain(|pin| valid_pins.contains(pin));
    }

    pub fn add_wire(&mut self, wire: WirePath) -> Result<(), WiringError> {
        if wire.id.trim().is_empty() { return Err(WiringError::EmptyId); }
        if self.wires.iter().any(|item| item.id == wire.id) { return Err(WiringError::DuplicateWire(wire.id)); }
        if wire.vertices.len() < 2 || wire.vertices.iter().any(|point| !point.is_finite())
            || wire.vertices.windows(2).any(|pair| pair[0] == pair[1] || (pair[0].x != pair[1].x && pair[0].y != pair[1].y)) {
            return Err(WiringError::InvalidRoute(wire.id));
        }
        for node in [&wire.start, &wire.end] {
            if matches!(node, WireNode::Junction(id) if id.trim().is_empty()) {
                return Err(WiringError::InvalidRoute(wire.id));
            }
            if let WireNode::Pin { component, pin } = node {
                if self.no_connect.contains(&(component.clone(), pin.clone())) {
                    return Err(WiringError::NoConnectAlreadyWired(component.clone(), pin.clone()));
                }
            }
        }
        self.wires.push(wire);
        Ok(())
    }

    pub fn add_label(&mut self, label: NetLabel) -> Result<(), WiringError> {
        if label.id.trim().is_empty() { return Err(WiringError::EmptyId); }
        if label.name.trim().is_empty() && !label.ground { return Err(WiringError::EmptyNetName); }
        if self.labels.iter().any(|item| item.id == label.id) { return Err(WiringError::DuplicateLabel(label.id)); }
        if let WireNode::Pin { component, pin } = &label.at {
            if self.no_connect.contains(&(component.clone(), pin.clone())) {
                return Err(WiringError::NoConnectAlreadyWired(component.clone(), pin.clone()));
            }
        }
        self.labels.push(label);
        Ok(())
    }

    pub fn add_bus(&mut self, bus: BusPath) -> Result<(), WiringError> {
        if bus.id.trim().is_empty() { return Err(WiringError::EmptyId); }
        if self.buses.iter().any(|item| item.id == bus.id) { return Err(WiringError::DuplicateBus(bus.id)); }
        if bus.name.trim().is_empty() || bus.members.is_empty()
            || !bus.start.is_finite() || !bus.end.is_finite() {
            return Err(WiringError::InvalidBus(bus.id));
        }
        let mut members = BTreeSet::new();
        if bus.members.iter().any(|member| member.trim().is_empty() || !members.insert(member)) {
            return Err(WiringError::InvalidBus(bus.id));
        }
        self.buses.push(bus);
        Ok(())
    }

    pub fn add_bus_entry(&mut self, entry: BusEntry) -> Result<(), WiringError> {
        if entry.id.trim().is_empty() { return Err(WiringError::EmptyId); }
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
                return Err(WiringError::NoConnectAlreadyWired(component.clone(), pin.clone()));
            }
        }
        self.bus_entries.push(entry);
        Ok(())
    }

    pub fn mark_no_connect(&mut self, component: ComponentId, pin: PinId) -> Result<(), WiringError> {
        if self.wires.iter().any(|wire| [&wire.start, &wire.end].iter().any(|node|
            matches!(node, WireNode::Pin { component: c, pin: p } if c == &component && p == &pin))) {
            return Err(WiringError::NoConnectAlreadyWired(component, pin));
        }
        self.no_connect.insert((component, pin));
        Ok(())
    }

    /// Convert this graph to the authoritative model-level connectivity input.
    /// Bus strokes remain presentation metadata until individual bus entries
    /// are expanded into ordinary pin wires.
    pub fn to_sheet(&self, model: &Model) -> Sheet {
        let mut sheet = Sheet { model: model.clone(), ..Sheet::default() };
        let mut split_points: Vec<Vec<Vec<Point>>> = self.wires.iter().map(|wire| {
            wire.vertices.windows(2).map(|pair| vec![pair[0], pair[1]]).collect()
        }).collect();
        for left in 0..self.wires.len() {
            for right in left..self.wires.len() {
                for (left_segment, left_pair) in self.wires[left].vertices.windows(2).enumerate() {
                    for (right_segment, right_pair) in self.wires[right].vertices.windows(2).enumerate() {
                        if left == right && left_segment >= right_segment { continue; }
                        for point in segment_intersections(left_pair[0], left_pair[1], right_pair[0], right_pair[1]) {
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
                points.sort_by(|a, b| distance_along(start, *a).total_cmp(&distance_along(start, *b)));
                points.dedup_by(|a, b| same_point(*a, *b));
                for point in points {
                    if path_nodes.last().is_none_or(|last| !same_point(last.0, point)) {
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
                sheet.wires.push(Wire(wire.start.endpoint(), Endpoint::from(Terminal::Junction(first.clone()))));
            }
            if let Some((_, last)) = path_nodes.last() {
                sheet.wires.push(Wire(Endpoint::from(Terminal::Junction(last.clone())), wire.end.endpoint()));
            }
            for (_, id) in path_nodes { sheet.junctions.insert(id); }
        }
        let mut groups: BTreeMap<(bool, String), (Vec<Endpoint>, Option<String>, bool, Option<String>)> = BTreeMap::new();
        for label in &self.labels {
            let key = (label.global, label.name.clone());
            let group = groups.entry(key).or_insert_with(|| (Vec::new(), None, false, None));
            group.0.push(label.at.endpoint());
            group.2 |= label.ground;
            if group.1.is_none() && !label.name.is_empty() { group.1 = Some(label.name.clone()); }
            if group.3.is_none() { group.3 = Some(label.id.clone()); }
        }
        for entry in &self.bus_entries {
            let group = groups.entry((false, entry.member.clone())).or_insert_with(|| (Vec::new(), Some(entry.member.clone()), false, None));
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
            sheet.nets.insert(id, NetDeclaration {
                endpoints,
                name: display_name,
                ground,
                ..NetDeclaration::default()
            });
        }
        sheet
    }
}

fn same_point(a: Point, b: Point) -> bool { a.x == b.x && a.y == b.y }
fn distance_along(start: Point, point: Point) -> f32 { (point.x - start.x).abs() + (point.y - start.y).abs() }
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
            return if low <= high { vec![Point::new(low, a.y), Point::new(high, a.y)] } else { Vec::new() };
        }
        if !ab_horizontal && a.x == c.x {
            let low = a.y.min(b.y).max(c.y.min(d.y));
            let high = a.y.max(b.y).min(c.y.max(d.y));
            return if low <= high { vec![Point::new(a.x, low), Point::new(a.x, high)] } else { Vec::new() };
        }
        return Vec::new();
    }
    let (h1, h2, v1, v2) = if ab_horizontal { (a, b, c, d) } else { (c, d, a, b) };
    let point = Point::new(v1.x, h1.y);
    let within = |value: f32, first: f32, second: f32| value >= first.min(second) && value <= first.max(second);
    if within(point.x, h1.x, h2.x) && within(point.y, v1.y, v2.y) { vec![point] } else { Vec::new() }
}
