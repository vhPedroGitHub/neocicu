//! PCB placement data bound to stable model component and pin identities.

use std::collections::{BTreeMap, BTreeSet};

use neocicu_model::{Component, ComponentId, Model, PinId};

use crate::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}
impl Point2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    pub fn rotate(self, radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::new(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadShape {
    Circle,
    Rectangle,
    Oval,
}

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
pub enum CopperLayer {
    Front,
    Back,
    Inner(u8),
}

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
        if !width_mm.is_finite()
            || !height_mm.is_finite()
            || !thickness_mm.is_finite()
            || width_mm <= 0.0
            || height_mm <= 0.0
            || thickness_mm <= 0.0
        {
            return Err(PcbError::InvalidBoard);
        }
        Ok(Self {
            width_mm,
            height_mm,
            thickness_mm,
            components: BTreeMap::new(),
            traces: Vec::new(),
        })
    }

    /// Place an explicit footprint at the same world origin as the schematic
    /// component. Every model pin must map to exactly one footprint pad.
    pub fn place_component(
        &mut self,
        component: &Component,
        footprint: &FootprintDefinition,
        origin: Point2,
        rotation_rad: f32,
    ) -> Result<(), PcbError> {
        validate_footprint(footprint)?;
        if !origin.is_finite() || !rotation_rad.is_finite() {
            return Err(PcbError::InvalidPlacement(component.id.clone()));
        }
        if self.components.contains_key(&component.id) {
            return Err(PcbError::DuplicateComponent(component.id.clone()));
        }
        let mut pads = BTreeMap::new();
        for pad in &footprint.pads {
            if pads.insert(pad.pin.clone(), pad.clone()).is_some() {
                return Err(PcbError::DuplicatePad(pad.pin.clone()));
            }
        }
        for pin in &component.pins {
            if !pads.contains_key(&pin.id) {
                return Err(PcbError::MissingPad {
                    component: component.id.clone(),
                    pin: pin.id.clone(),
                });
            }
        }
        let placed = PlacedFootprint {
            component: component.id.clone(),
            reference: component.reference.clone(),
            footprint_id: footprint.id.clone(),
            origin,
            rotation_rad,
            pads,
        };
        if !self.footprint_inside_board(&placed, footprint) {
            return Err(PcbError::OutsideBoard(component.id.clone()));
        }
        self.components.insert(component.id.clone(), placed);
        Ok(())
    }

    /// Add a track only after its geometry and explicit net name are valid.
    pub fn add_trace(&mut self, trace: CopperTrace) -> Result<(), PcbError> {
        if trace.net.trim().is_empty()
            || !trace.width_mm.is_finite()
            || trace.width_mm <= 0.0
            || trace.points.len() < 2
            || trace.points.iter().any(|point| !point.is_finite())
        {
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
        let ids: BTreeSet<_> = model
            .components
            .iter()
            .map(|component| component.id.clone())
            .collect();
        if self.components.keys().any(|id| !ids.contains(id)) {
            return Err(PcbError::InvalidBoard);
        }
        Ok(())
    }

    fn footprint_inside_board(
        &self,
        placed: &PlacedFootprint,
        footprint: &FootprintDefinition,
    ) -> bool {
        let half_board_x = self.width_mm * 0.5;
        let half_board_y = self.height_mm * 0.5;
        let half_fp_x = footprint.width_mm * 0.5;
        let half_fp_y = footprint.height_mm * 0.5;
        let corners = [
            Point2::new(-half_fp_x, -half_fp_y),
            Point2::new(half_fp_x, -half_fp_y),
            Point2::new(half_fp_x, half_fp_y),
            Point2::new(-half_fp_x, half_fp_y),
        ];
        corners
            .iter()
            .map(|corner| placed.origin.add(corner.rotate(placed.rotation_rad)))
            .all(|point| point.x.abs() <= half_board_x && point.y.abs() <= half_board_y)
    }
}

impl Point2 {
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

fn validate_footprint(footprint: &FootprintDefinition) -> Result<(), PcbError> {
    if footprint.id.trim().is_empty()
        || !footprint.width_mm.is_finite()
        || !footprint.height_mm.is_finite()
        || footprint.width_mm <= 0.0
        || footprint.height_mm <= 0.0
        || footprint.pads.is_empty()
        || footprint.pads.iter().any(|pad| {
            !pad.center.is_finite()
                || !pad.size.is_finite()
                || pad.size.x <= 0.0
                || pad.size.y <= 0.0
        })
        || footprint
            .body_outline
            .iter()
            .any(|point| !point.is_finite())
    {
        return Err(PcbError::InvalidFootprint(footprint.id.clone()));
    }
    let mut pins = BTreeSet::new();
    for pad in &footprint.pads {
        if !pins.insert(pad.pin.clone()) {
            return Err(PcbError::DuplicatePad(pad.pin.clone()));
        }
        if pad.pin.as_str().trim().is_empty()
            || pad.center.x.abs() + pad.size.x * 0.5 > footprint.width_mm * 0.5
            || pad.center.y.abs() + pad.size.y * 0.5 > footprint.height_mm * 0.5
        {
            return Err(PcbError::InvalidFootprint(footprint.id.clone()));
        }
    }
    if footprint.body_outline.iter().any(|point| {
        point.x.abs() > footprint.width_mm * 0.5 || point.y.abs() > footprint.height_mm * 0.5
    }) {
        return Err(PcbError::InvalidFootprint(footprint.id.clone()));
    }
    Ok(())
}

/// Lift a 2D board point to the board's top surface in Z-up millimetres.
pub fn board_point_3d(board: &PcbBoard, point: Point2) -> Vec3 {
    Vec3::new(point.x, point.y, board.thickness_mm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::{ComponentKind, Pin, PinKind};

    fn fixture() -> (Component, FootprintDefinition) {
        let mut component = Component::new("U1", ComponentKind::Other, "test");
        component.pins.push(Pin::new("A", PinKind::Passive));
        let footprint = FootprintDefinition {
            id: "test:two-pad".into(),
            width_mm: 4.0,
            height_mm: 2.0,
            pads: vec![FootprintPad {
                pin: PinId::from("A"),
                center: Point2::new(1.0, 0.0),
                size: Point2::new(1.0, 1.0),
                shape: PadShape::Rectangle,
                plated: true,
            }],
            body_outline: vec![Point2::new(-1.0, -0.5), Point2::new(1.0, 0.5)],
        };
        (component, footprint)
    }

    #[test]
    fn placement_preserves_pin_identity_and_rotates_pad_position() {
        let (component, footprint) = fixture();
        let mut board = PcbBoard::new(20.0, 10.0, 1.6).unwrap();
        let origin = Point2::new(2.0, -1.0);
        board
            .place_component(&component, &footprint, origin, std::f32::consts::FRAC_PI_2)
            .unwrap();
        let position = board
            .pad_position(&component.id, &PinId::from("A"))
            .unwrap();
        assert!((position.x - 2.0).abs() < 1e-6);
        assert!((position.y - 0.0).abs() < 1e-6);
        assert!(board
            .pad_position(&component.id, &PinId::from("missing"))
            .is_none());
    }

    #[test]
    fn placement_rejects_outside_board_and_missing_model_pad() {
        let (component, footprint) = fixture();
        let mut board = PcbBoard::new(6.0, 6.0, 1.6).unwrap();
        assert_eq!(
            board.place_component(&component, &footprint, Point2::new(2.0, 0.0), 0.0),
            Err(PcbError::OutsideBoard(component.id.clone()))
        );

        let mut missing_pad_component = component.clone();
        missing_pad_component
            .pins
            .push(Pin::new("B", PinKind::Passive));
        assert_eq!(
            board.place_component(
                &missing_pad_component,
                &footprint,
                Point2::new(0.0, 0.0),
                0.0
            ),
            Err(PcbError::MissingPad {
                component: component.id,
                pin: PinId::from("B"),
            })
        );
    }

    #[test]
    fn trace_validation_is_atomic_and_board_surface_is_z_up() {
        let mut board = PcbBoard::new(10.0, 8.0, 1.6).unwrap();
        let invalid = CopperTrace {
            net: " ".into(),
            layer: CopperLayer::Front,
            width_mm: 0.2,
            points: vec![Point2::new(0.0, 0.0), Point2::new(1.0, 0.0)],
        };
        assert_eq!(board.add_trace(invalid), Err(PcbError::InvalidTrace));
        assert!(board.traces.is_empty());

        board
            .add_trace(CopperTrace {
                net: "GND".into(),
                layer: CopperLayer::Back,
                width_mm: 0.2,
                points: vec![Point2::new(0.0, 0.0), Point2::new(1.0, 0.0)],
            })
            .unwrap();
        assert_eq!(board.traces.len(), 1);
        assert_eq!(
            board_point_3d(&board, Point2::new(3.0, -2.0)),
            Vec3::new(3.0, -2.0, 1.6)
        );
    }
}
