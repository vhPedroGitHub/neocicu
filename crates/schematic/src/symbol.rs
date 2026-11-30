//! Schematic symbol definitions and searchable symbol catalog.
//!
//! Symbol geometry is expressed in millimetres. Pin IDs deliberately match
//! model pin IDs so placement never depends on display order or pin names.

use std::collections::BTreeSet;

use neocicu_model::{ComponentKind, Pin, PinId};
use serde::{Deserialize, Serialize};

use crate::{Point, Size};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolPin {
    pub pin: Pin,
    pub position: Point,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolDefinition {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: ComponentKind,
    pub body: Size,
    pub pins: Vec<SymbolPin>,
    /// Vector primitives in symbol-local millimetres.
    #[serde(default)]
    pub graphics: Vec<SymbolGraphic>,
    /// Alternative graphical forms sharing the same electrical pin contract.
    #[serde(default)]
    pub variants: Vec<SymbolVariant>,
    /// Custom definitions can be stored by callers and serialized with projects.
    #[serde(default)]
    pub custom: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SymbolGraphic {
    Line { from: Point, to: Point },
    Circle { center: Point, radius: f32 },
    Polyline { points: Vec<Point>, closed: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolVariant {
    pub id: String,
    pub name: String,
    pub body: Size,
    pub pins: Vec<SymbolPin>,
    #[serde(default)]
    pub graphics: Vec<SymbolGraphic>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolError {
    EmptyId,
    EmptyName,
    InvalidBody,
    NoPins,
    DuplicatePin(PinId),
    InvalidPinPosition(PinId),
    InvalidGraphic,
    VariantContract(String),
}

impl SymbolDefinition {
    pub fn validate(&self) -> Result<(), SymbolError> {
        if self.id.trim().is_empty() {
            return Err(SymbolError::EmptyId);
        }
        if self.name.trim().is_empty() {
            return Err(SymbolError::EmptyName);
        }
        validate_body(self.body)?;
        validate_pins(&self.pins)?;
        validate_graphics(&self.graphics)?;
        for variant in &self.variants {
            if variant.id.trim().is_empty() || variant.name.trim().is_empty() {
                return Err(SymbolError::VariantContract(variant.id.clone()));
            }
            validate_body(variant.body)?;
            validate_pins(&variant.pins)?;
            validate_graphics(&variant.graphics)?;
            if pin_ids(&variant.pins) != pin_ids(&self.pins) {
                return Err(SymbolError::VariantContract(variant.id.clone()));
            }
        }
        Ok(())
    }
}

fn validate_graphics(graphics: &[SymbolGraphic]) -> Result<(), SymbolError> {
    for graphic in graphics {
        let valid = match graphic {
            SymbolGraphic::Line { from, to } => from.is_finite() && to.is_finite() && from != to,
            SymbolGraphic::Circle { center, radius } => {
                center.is_finite() && radius.is_finite() && *radius > 0.0
            }
            SymbolGraphic::Polyline { points, closed } => {
                points.len() >= if *closed { 3 } else { 2 }
                    && points.iter().all(|point| point.is_finite())
            }
        };
        if !valid {
            return Err(SymbolError::InvalidGraphic);
        }
    }
    Ok(())
}

fn validate_body(body: Size) -> Result<(), SymbolError> {
    if !body.width.is_finite()
        || !body.height.is_finite()
        || body.width <= 0.0
        || body.height <= 0.0
    {
        Err(SymbolError::InvalidBody)
    } else {
        Ok(())
    }
}

fn pin_ids(pins: &[SymbolPin]) -> BTreeSet<PinId> {
    pins.iter().map(|p| p.pin.id.clone()).collect()
}

fn validate_pins(pins: &[SymbolPin]) -> Result<(), SymbolError> {
    if pins.is_empty() {
        return Err(SymbolError::NoPins);
    }
    let mut ids = BTreeSet::new();
    for p in pins {
        if !ids.insert(p.pin.id.clone()) {
            return Err(SymbolError::DuplicatePin(p.pin.id.clone()));
        }
        if !p.position.is_finite() {
            return Err(SymbolError::InvalidPinPosition(p.pin.id.clone()));
        }
    }
    Ok(())
}

/// In-memory catalog. Built-ins are intentionally generic symbol shapes, not
/// vendor-specific artwork; callers can add validated custom definitions.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SymbolLibrary {
    symbols: Vec<SymbolDefinition>,
}

impl SymbolLibrary {
    pub fn builtins() -> Self {
        let mut library = Self::default();
        for symbol in builtin_symbols() {
            library.symbols.push(symbol);
        }
        library
    }

    pub fn symbols(&self) -> &[SymbolDefinition] {
        &self.symbols
    }

    pub fn add(&mut self, symbol: SymbolDefinition) -> Result<(), SymbolError> {
        symbol.validate()?;
        if let Some(existing) = self.symbols.iter_mut().find(|item| item.id == symbol.id) {
            *existing = symbol;
        } else {
            self.symbols.push(symbol);
        }
        self.symbols.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&SymbolDefinition> {
        self.symbols.iter().find(|symbol| symbol.id == id)
    }

    pub fn resolve_variant(&self, id: &str, variant_id: &str) -> Option<SymbolDefinition> {
        let base = self.get(id)?;
        let variant = base
            .variants
            .iter()
            .find(|variant| variant.id == variant_id)?;
        let mut resolved = base.clone();
        resolved.id = format!("{}@{}", base.id, variant.id);
        resolved.name = variant.name.clone();
        resolved.body = variant.body;
        resolved.pins = variant.pins.clone();
        resolved.graphics = variant.graphics.clone();
        resolved.variants.clear();
        Some(resolved)
    }

    pub fn search(&self, query: &str, kind: Option<ComponentKind>) -> Vec<&SymbolDefinition> {
        let query = query.trim().to_lowercase();
        self.symbols
            .iter()
            .filter(|symbol| kind.is_none_or(|k| symbol.kind == k))
            .filter(|symbol| {
                query.is_empty()
                    || symbol.name.to_lowercase().contains(&query)
                    || symbol.id.to_lowercase().contains(&query)
                    || symbol.description.to_lowercase().contains(&query)
            })
            .collect()
    }
}

fn pin(id: &str, name: &str, kind: neocicu_model::PinKind, x: f32, y: f32) -> SymbolPin {
    SymbolPin {
        pin: Pin::new(id, kind).with_name(name),
        position: Point::new(x, y),
    }
}

fn builtin_symbols() -> Vec<SymbolDefinition> {
    use neocicu_model::PinKind::{Input, Output, Passive, PowerIn};
    let mut values = Vec::new();
    let two_terminal = [
        (
            "resistor",
            "Resistor",
            ComponentKind::Resistor,
            "Passive two-terminal resistor",
        ),
        (
            "capacitor",
            "Capacitor",
            ComponentKind::Capacitor,
            "Passive two-terminal capacitor",
        ),
        (
            "inductor",
            "Inductor",
            ComponentKind::Inductor,
            "Passive two-terminal inductor",
        ),
        (
            "voltage_source",
            "Voltage source",
            ComponentKind::VoltageSource,
            "Independent voltage source",
        ),
        (
            "current_source",
            "Current source",
            ComponentKind::CurrentSource,
            "Independent current source",
        ),
    ];
    for (id, name, kind, description) in two_terminal {
        let variants = if kind == ComponentKind::Resistor {
            vec![SymbolVariant {
                id: "iec".into(),
                name: "Resistor (IEC rectangle)".into(),
                body: Size::new(10.0, 6.0),
                pins: vec![
                    pin("1", "1", Passive, -10.0, 0.0),
                    pin("2", "2", Passive, 10.0, 0.0),
                ],
                graphics: vec![SymbolGraphic::Polyline {
                    points: vec![
                        Point::new(-4.0, -2.0),
                        Point::new(4.0, -2.0),
                        Point::new(4.0, 2.0),
                        Point::new(-4.0, 2.0),
                    ],
                    closed: true,
                }],
            }]
        } else {
            vec![]
        };
        values.push(SymbolDefinition {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            kind,
            body: Size::new(10.0, 6.0),
            pins: vec![
                pin("1", "1", Passive, -10.0, 0.0),
                pin("2", "2", Passive, 10.0, 0.0),
            ],
            graphics: graphics_for(kind),
            variants,
            custom: false,
        });
    }
    values.push(SymbolDefinition {
        id: "op_amp".into(),
        name: "Operational amplifier".into(),
        description: "Generic five-terminal op amp".into(),
        kind: ComponentKind::OpAmp,
        body: Size::new(16.0, 20.0),
        pins: vec![
            pin("in_minus", "−", Input, -16.0, 5.0),
            pin("in_plus", "+", Input, -16.0, -5.0),
            pin("out", "OUT", Output, 16.0, 0.0),
            pin("v_plus", "V+", PowerIn, 0.0, -14.0),
            pin("v_minus", "V−", PowerIn, 0.0, 14.0),
        ],
        graphics: vec![SymbolGraphic::Polyline {
            points: vec![
                Point::new(-6.0, -8.0),
                Point::new(-6.0, 8.0),
                Point::new(8.0, 0.0),
            ],
            closed: true,
        }],
        variants: vec![],
        custom: false,
    });
    values.push(SymbolDefinition {
        id: "diode".into(),
        name: "Diode".into(),
        description: "Generic two-terminal diode".into(),
        kind: ComponentKind::Diode,
        body: Size::new(10.0, 8.0),
        pins: vec![
            pin("anode", "A", Passive, -10.0, 0.0),
            pin("cathode", "K", Passive, 10.0, 0.0),
        ],
        graphics: vec![
            SymbolGraphic::Polyline {
                points: vec![
                    Point::new(-3.0, -4.0),
                    Point::new(-3.0, 4.0),
                    Point::new(3.0, 0.0),
                ],
                closed: true,
            },
            SymbolGraphic::Line {
                from: Point::new(3.0, -4.0),
                to: Point::new(3.0, 4.0),
            },
        ],
        variants: vec![],
        custom: false,
    });
    for (id, name, kind, gate_name) in [
        ("bjt_npn", "NPN transistor", ComponentKind::BjtNpn, "B"),
        ("bjt_pnp", "PNP transistor", ComponentKind::BjtPnp, "B"),
    ] {
        values.push(SymbolDefinition {
            id: id.into(),
            name: name.into(),
            description: "Generic three-terminal bipolar transistor".into(),
            kind,
            body: Size::new(10.0, 12.0),
            pins: vec![
                pin("base", gate_name, Passive, -10.0, 0.0),
                pin("collector", "C", Passive, 10.0, -8.0),
                pin("emitter", "E", Passive, 10.0, 8.0),
            ],
            graphics: vec![
                SymbolGraphic::Circle {
                    center: Point::ZERO,
                    radius: 4.5,
                },
                SymbolGraphic::Line {
                    from: Point::new(-4.0, 0.0),
                    to: Point::new(4.0, -3.0),
                },
                SymbolGraphic::Line {
                    from: Point::new(4.0, -3.0),
                    to: Point::new(4.0, 3.0),
                },
                SymbolGraphic::Line {
                    from: Point::new(4.0, 3.0),
                    to: Point::new(-4.0, 0.0),
                },
            ],
            variants: vec![],
            custom: false,
        });
    }
    for (id, name, kind) in [
        ("mosfet_n", "N-channel MOSFET", ComponentKind::MosfetN),
        ("mosfet_p", "P-channel MOSFET", ComponentKind::MosfetP),
    ] {
        values.push(SymbolDefinition {
            id: id.into(),
            name: name.into(),
            description: "Generic four-terminal MOSFET".into(),
            kind,
            body: Size::new(10.0, 12.0),
            pins: vec![
                pin("gate", "G", Input, -10.0, 0.0),
                pin("drain", "D", Passive, 10.0, -8.0),
                pin("source", "S", Passive, 10.0, 8.0),
                pin("body", "B", Passive, 0.0, 14.0),
            ],
            graphics: vec![
                SymbolGraphic::Line {
                    from: Point::new(-3.0, -6.0),
                    to: Point::new(-3.0, 6.0),
                },
                SymbolGraphic::Line {
                    from: Point::new(3.0, -6.0),
                    to: Point::new(3.0, -2.0),
                },
                SymbolGraphic::Line {
                    from: Point::new(3.0, 2.0),
                    to: Point::new(3.0, 6.0),
                },
                SymbolGraphic::Line {
                    from: Point::new(-3.0, -3.0),
                    to: Point::new(3.0, -3.0),
                },
                SymbolGraphic::Line {
                    from: Point::new(-3.0, 3.0),
                    to: Point::new(3.0, 3.0),
                },
            ],
            variants: vec![],
            custom: false,
        });
    }
    values.push(SymbolDefinition {
        id: "logic_gate".into(),
        name: "Logic gate".into(),
        description: "Generic two-input logic gate".into(),
        kind: ComponentKind::LogicGate,
        body: Size::new(12.0, 12.0),
        pins: vec![
            pin("a", "A", Input, -12.0, -4.0),
            pin("b", "B", Input, -12.0, 4.0),
            pin("y", "Y", Output, 12.0, 0.0),
        ],
        graphics: vec![SymbolGraphic::Polyline {
            points: vec![
                Point::new(-5.0, -5.0),
                Point::new(2.0, -5.0),
                Point::new(6.0, 0.0),
                Point::new(2.0, 5.0),
                Point::new(-5.0, 5.0),
            ],
            closed: true,
        }],
        variants: vec![],
        custom: false,
    });
    values.push(SymbolDefinition {
        id: "connector_2".into(),
        name: "2-pin connector".into(),
        description: "Generic two-pin connector".into(),
        kind: ComponentKind::Connector,
        body: Size::new(8.0, 8.0),
        pins: vec![
            pin("1", "1", Passive, -8.0, -3.0),
            pin("2", "2", Passive, -8.0, 3.0),
        ],
        graphics: vec![SymbolGraphic::Polyline {
            points: vec![
                Point::new(-2.0, -4.0),
                Point::new(4.0, -4.0),
                Point::new(4.0, 4.0),
                Point::new(-2.0, 4.0),
            ],
            closed: true,
        }],
        variants: vec![],
        custom: false,
    });
    values
}

fn graphics_for(kind: ComponentKind) -> Vec<SymbolGraphic> {
    use SymbolGraphic::{Circle, Line, Polyline};
    match kind {
        ComponentKind::Resistor => vec![Polyline {
            points: vec![
                Point::new(-5.0, 0.0),
                Point::new(-3.0, -2.0),
                Point::new(-1.0, 2.0),
                Point::new(1.0, -2.0),
                Point::new(3.0, 2.0),
                Point::new(5.0, 0.0),
            ],
            closed: false,
        }],
        ComponentKind::Capacitor => vec![
            Line {
                from: Point::new(-1.0, -3.0),
                to: Point::new(-1.0, 3.0),
            },
            Line {
                from: Point::new(1.0, -3.0),
                to: Point::new(1.0, 3.0),
            },
        ],
        ComponentKind::Inductor => vec![Polyline {
            points: vec![
                Point::new(-5.0, 0.0),
                Point::new(-4.0, -2.0),
                Point::new(-2.0, -3.0),
                Point::new(0.0, -2.0),
                Point::new(1.0, 0.0),
                Point::new(2.0, 2.0),
                Point::new(4.0, 3.0),
                Point::new(5.0, 0.0),
            ],
            closed: false,
        }],
        ComponentKind::VoltageSource => vec![
            Circle {
                center: Point::ZERO,
                radius: 3.0,
            },
            Line {
                from: Point::new(-1.5, 0.0),
                to: Point::new(1.5, 0.0),
            },
        ],
        ComponentKind::CurrentSource => vec![
            Circle {
                center: Point::ZERO,
                radius: 3.0,
            },
            Line {
                from: Point::new(0.0, -1.5),
                to: Point::new(0.0, 1.5),
            },
        ],
        _ => Vec::new(),
    }
}
