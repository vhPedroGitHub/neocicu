//! PCB placement data bound to stable model component and pin identities.

use std::collections::{BTreeMap, BTreeSet};

use neocicu_model::{Component, ComponentId, Model, PinId};

use crate::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point2 { pub x: f32, pub y: f32 }
impl Point2 {
    pub const fn new(x: f32, y: f32) -> Self { Self { x, y } }
    pub fn is_finite(self) -> bool { self.x.is_finite() && self.y.is_finite() }
    pub fn rotate(self, radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::new(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadShape { Circle, Rectangle, Oval }

#[derive(Clone, Debug, PartialEq)]
pub struct FootprintPad {
    pub pin: PinId,
    pub center: Point2,
    pub size: Point2,
    pub shape: PadShape,
    pub plated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FootprintDefinition {
    pub id: String,
    pub width_mm: f32,
    pub height_mm: f32,
    pub pads: Vec<FootprintPad>,
    pub body_outline: Vec<Point2>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedFootprint {
    pub component: ComponentId,
    pub reference: String,
    pub footprint_id: String,
    pub origin: Point2,
    pub rotation_rad: f32,
    pub pads: BTreeMap<PinId, FootprintPad>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopperLayer { Front, Back, Inner(u8) }

#[derive(Clone, Debug, PartialEq)]
pub struct CopperTrace {
    pub net: String,
    pub layer: CopperLayer,
    pub width_mm: f32,
    pub points: Vec<Point2>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbBoard {
    pub width_mm: f32,
    pub height_mm: f32,
    pub thickness_mm: f32,
    pub components: BTreeMap<ComponentId, PlacedFootprint>,
    pub traces: Vec<CopperTrace>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PcbError {
    InvalidBoard,
    InvalidFootprint(String),
    MissingFootprint(String),
    MissingPad { component: ComponentId, pin: PinId },
    DuplicatePad(PinId),
    DuplicateComponent(ComponentId),
    InvalidPlacement(ComponentId),
    OutsideBoard(ComponentId),
    InvalidTrace,
}

impl PcbBoard {
    pub fn new(width_mm: f32, height_mm: f32, thickness_mm: f32) -> Result<Self, PcbError> {
        if !width_mm.is_finite() || !height_mm.is_finite() || !thickness_mm.is_finite()
            || width_mm <= 0.0 || height_mm <= 0.0 || thickness_mm <= 0.0 {
            return Err(PcbError::InvalidBoard);
        }
        Ok(Self { width_mm, height_mm, thickness_mm, components: BTreeMap::new(), traces: Vec::new() })
    }

    /// Place an explicit footprint at the same world origin as the schematic
    /// component. Every model pin must map to exactly one footprint pad.
    pub fn place_component(&mut self, component: &Component, footprint: &FootprintDefinition, origin: Point2, rotation_rad: f32) -> Result<(), PcbError> {
        validate_footprint(footprint)?;
        if !origin.is_finite() || !rotation_rad.is_finite() { return Err(PcbError::InvalidPlacement(component.id.clone())); }
        if self.components.contains_key(&component.id) { return Err(PcbError::DuplicateComponent(component.id.clone())); }
        let mut pads = BTreeMap::new();
        for pad in &footprint.pads {
            if pads.insert(pad.pin.clone(), pad.clone()).is_some() { return Err(PcbError::DuplicatePad(pad.pin.clone())); }
        }
        for pin in &component.pins {
            if !pads.contains_key(&pin.id) { return Err(PcbError::MissingPad { component: component.id.clone(), pin: pin.id.clone() }); }
        }
        let placed = PlacedFootprint { component: component.id.clone(), reference: component.reference.clone(), footprint_id: footprint.id.clone(), origin, rotation_rad, pads };
        if !self.footprint_inside_board(&placed, footprint) { return Err(PcbError::OutsideBoard(component.id.clone())); }
        self.components.insert(component.id.clone(), placed);
        Ok(())
    }

    /// Add a track only after its geometry and explicit net name are valid.
    pub fn add_trace(&mut self, trace: CopperTrace) -> Result<(), PcbError> {
        if trace.net.trim().is_empty() || !trace.width_mm.is_finite() || trace.width_mm <= 0.0
            || trace.points.len() < 2 || trace.points.iter().any(|point| !point.is_finite()) {
            return Err(PcbError::InvalidTrace);
        }
        self.traces.push(trace);
        Ok(())
    }

    pub fn pad_position(&self, component: &ComponentId, pin: &PinId) -> Option<Point2> {
        let placed = self.components.get(component)?;
        let pad = placed.pads.get(pin)?;
        Some(placed.origin.add(pad.center.rotate(placed.rotation_rad)))
    }

    pub fn validate_model_coverage(&self, model: &Model) -> Result<(), PcbError> {
        let ids: BTreeSet<_> = model.components.iter().map(|component| component.id.clone()).collect();
        if self.components.keys().any(|id| !ids.contains(id)) { return Err(PcbError::InvalidBoard); }
        Ok(())
    }

    fn footprint_inside_board(&self, placed: &PlacedFootprint, footprint: &FootprintDefinition) -> bool {
        let half_board_x = self.width_mm * 0.5;
        let half_board_y = self.height_mm * 0.5;
        let half_fp_x = footprint.width_mm * 0.5;
        let half_fp_y = footprint.height_mm * 0.5;
        let corners = [Point2::new(-half_fp_x,-half_fp_y), Point2::new(half_fp_x,-half_fp_y), Point2::new(half_fp_x,half_fp_y), Point2::new(-half_fp_x,half_fp_y)];
        corners.iter().map(|corner| placed.origin.add(corner.rotate(placed.rotation_rad))).all(|point| point.x.abs() <= half_board_x && point.y.abs() <= half_board_y)
    }
}

impl Point2 {
    fn add(self, other: Self) -> Self { Self::new(self.x + other.x, self.y + other.y) }
}

fn validate_footprint(footprint: &FootprintDefinition) -> Result<(), PcbError> {
    if footprint.id.trim().is_empty() || !footprint.width_mm.is_finite() || !footprint.height_mm.is_finite()
        || footprint.width_mm <= 0.0 || footprint.height_mm <= 0.0 || footprint.pads.is_empty()
        || footprint.pads.iter().any(|pad| !pad.center.is_finite() || !pad.size.is_finite() || pad.size.x <= 0.0 || pad.size.y <= 0.0)
        || footprint.body_outline.iter().any(|point| !point.is_finite()) {
        return Err(PcbError::InvalidFootprint(footprint.id.clone()));
    }
    let mut pins = BTreeSet::new();
    for pad in &footprint.pads {
        if !pins.insert(pad.pin.clone()) { return Err(PcbError::DuplicatePad(pad.pin.clone())); }
        if pad.pin.as_str().trim().is_empty()
            || pad.center.x.abs() + pad.size.x * 0.5 > footprint.width_mm * 0.5
            || pad.center.y.abs() + pad.size.y * 0.5 > footprint.height_mm * 0.5 {
            return Err(PcbError::InvalidFootprint(footprint.id.clone()));
        }
    }
    if footprint.body_outline.iter().any(|point| point.x.abs() > footprint.width_mm * 0.5 || point.y.abs() > footprint.height_mm * 0.5) {
        return Err(PcbError::InvalidFootprint(footprint.id.clone()));
    }
    Ok(())
}

/// Lift a 2D board point to the board's top surface in Z-up millimetres.
pub fn board_point_3d(board: &PcbBoard, point: Point2) -> Vec3 {
    Vec3::new(point.x, point.y, board.thickness_mm)
}
