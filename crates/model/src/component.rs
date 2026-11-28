//! The versionable component instance schema.
//!
//! [`Component`] is the stable contract consumed by T-111 and T-112 (see
//! crate-level docs). It keeps the scaffold fields `reference`, `kind`,
//! `value`, and adds a versioned, serde-stable schema: stable instance id,
//! pins, typed parameters with units, model/symbol/footprint/3D references.
//!
//! No netlist, no expression evaluation, no disk persistence, no third-party
//! catalog. Round-trip is via `serde` (e.g. JSON) in memory.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;
use crate::kind::ComponentKind;
use crate::parameter::Parameter;
use crate::pin::Pin;
use crate::reference::{FootprintRef, ModelRef, Resource3DRef, SymbolRef};

/// Current component schema version emitted by this crate.
///
/// Bumped only on a schema change; see crate-level "Versioning". Component
/// `schema_version` defaults to this on construction. Deserialization accepts
/// `1..=COMPONENT_SCHEMA_VERSION`; a missing `schema_version` in input reads
/// as `1`. [`Component::validate`] rejects `0` and versions newer than this.
pub const COMPONENT_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    COMPONENT_SCHEMA_VERSION
}

/// Stable unique identifier for a component instance.
///
/// Distinct from `reference` (the human designator `R1`, which may change):
/// `id` is what T-112 keys nets on. Serde-transparent string. Unique within
/// one [`crate::Model`]; stable across renames of `reference`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ComponentId(String);

impl ComponentId {
    /// Create an id. Non-emptiness is checked by [`Component::validate`].
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume into the inner string.
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl std::fmt::Display for ComponentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for ComponentId {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for ComponentId {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

impl Default for ComponentId {
    fn default() -> Self {
        Self::new("")
    }
}

/// A placed component instance.
///
/// Scaffold-compatible: `reference`, `kind`, `value` keep their original
/// meaning and constructor path ([`crate::Model::add_component`]); all other
/// fields are new, `#[serde(default)]`, and skipped when empty where
/// appropriate, so minimal `{reference,kind,value}` JSON still reads and
/// older consumers keep working. Unknown JSON fields are ignored on read
/// (forward compatibility). Use [`Component::new`] plus builder methods, or
/// set public fields directly, then [`Component::validate`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    /// Reference designator shown in the schematic (e.g. `R1`, `U3`).
    /// Required, non-empty; unique per [`crate::Model`]; may change without
    /// breaking nets because [`Component::id`] is the stable key.
    #[serde(default)]
    pub reference: String,
    /// Kind of circuit element.
    #[serde(default)]
    pub kind: ComponentKind,
    /// Scaffold raw value string (e.g. `"1k"`, `"100n"`, `"STM32F103"`).
    ///
    /// Kept for compatibility. The authoritative typed data is
    /// [`Component::parameters`]; T-111 will parse `value` into a
    /// [`crate::ParameterValue`] + [`crate::Unit`]. Empty is allowed.
    #[serde(default)]
    pub value: String,

    /// Component schema version. See [`COMPONENT_SCHEMA_VERSION`].
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,

    /// Stable unique instance id (not the `reference`). Required for
    /// validation; [`Component::new`] seeds it from `reference`.
    #[serde(default)]
    pub id: ComponentId,

    /// Optional human-readable display name distinct from `reference`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,

    /// Pins with stable identifiers. Order is presentation only; identity is
    /// [`crate::Pin::id`]. Connectivity (nets) is T-112.
    #[serde(default)]
    pub pins: Vec<Pin>,

    /// Typed parameters with units. Names unique within the component.
    #[serde(default)]
    pub parameters: Vec<Parameter>,

    /// Attached external model references. May be empty; see [`ModelRef`].
    #[serde(default)]
    pub models: Vec<ModelRef>,

    /// Optional schematic symbol reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<SymbolRef>,

    /// Optional PCB footprint reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<FootprintRef>,

    /// Optional 3D resource references. May be empty; see [`Resource3DRef`].
    #[serde(default)]
    pub resources_3d: Vec<Resource3DRef>,
}

impl Component {
    /// Create a component. `schema_version` = [`COMPONENT_SCHEMA_VERSION`],
    /// `id` seeded from `reference`, everything else empty.
    pub fn new(
        reference: impl Into<String>,
        kind: ComponentKind,
        value: impl Into<String>,
    ) -> Self {
        let reference = reference.into();
        Self {
            id: ComponentId::new(reference.clone()),
            reference,
            kind,
            value: value.into(),
            schema_version: COMPONENT_SCHEMA_VERSION,
            name: None,
            pins: Vec::new(),
            parameters: Vec::new(),
            models: Vec::new(),
            symbol: None,
            footprint: None,
            resources_3d: Vec::new(),
        }
    }

    /// Builder: override stable instance id.
    pub fn with_id(mut self, id: impl Into<ComponentId>) -> Self {
        self.id = id.into();
        self
    }

    /// Builder: set display name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Builder: append a pin.
    pub fn with_pin(mut self, pin: Pin) -> Self {
        self.pins.push(pin);
        self
    }

    /// Builder: replace pins.
    pub fn with_pins(mut self, pins: Vec<Pin>) -> Self {
        self.pins = pins;
        self
    }

    /// Builder: append a typed parameter.
    pub fn with_parameter(mut self, parameter: Parameter) -> Self {
        self.parameters.push(parameter);
        self
    }

    /// Builder: replace parameters.
    pub fn with_parameters(mut self, parameters: Vec<Parameter>) -> Self {
        self.parameters = parameters;
        self
    }

    /// Builder: attach a model reference ("model attach").
    pub fn with_model(mut self, model: ModelRef) -> Self {
        self.models.push(model);
        self
    }

    /// Builder: attach a symbol reference.
    pub fn with_symbol(mut self, symbol: SymbolRef) -> Self {
        self.symbol = Some(symbol);
        self
    }

    /// Builder: attach a footprint reference.
    pub fn with_footprint(mut self, footprint: FootprintRef) -> Self {
        self.footprint = Some(footprint);
        self
    }

    /// Builder: attach a 3D resource reference.
    pub fn with_resource_3d(mut self, resource: Resource3DRef) -> Self {
        self.resources_3d.push(resource);
        self
    }

    /// Find a pin by stable id.
    pub fn pin(&self, id: &str) -> Option<&Pin> {
        self.pins.iter().find(|p| p.id.as_str() == id)
    }

    /// Find a typed parameter by stable name.
    pub fn parameter(&self, name: &str) -> Option<&Parameter> {
        self.parameters.iter().find(|p| p.name == name)
    }

    /// Structural validation.
    ///
    /// Checks schema version, non-empty `reference`/`id`, per-pin and
    /// per-parameter validity, uniqueness of pin ids / pin numbers /
    /// parameter names, and reference well-formedness. It does **not** check
    /// that referenced models/symbols/footprints/3D resources exist (no
    /// catalog, no disk), nor evaluate expressions (T-111), nor check
    /// connectivity (T-112).
    ///
    /// # Errors
    /// Returns the first [`ValidationError`] encountered.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.schema_version == 0 || self.schema_version > COMPONENT_SCHEMA_VERSION {
            return Err(ValidationError::UnsupportedSchemaVersion {
                found: self.schema_version,
                supported: COMPONENT_SCHEMA_VERSION,
            });
        }
        if self.reference.trim().is_empty() {
            return Err(ValidationError::EmptyField {
                field: "reference".to_string(),
            });
        }
        if self.reference.chars().any(char::is_whitespace) {
            return Err(ValidationError::WhitespaceInField {
                field: "reference".to_string(),
                value: self.reference.clone(),
            });
        }
        if self.id.as_str().trim().is_empty() {
            return Err(ValidationError::EmptyField {
                field: "id".to_string(),
            });
        }

        let component_key = if self.id.as_str().is_empty() {
            self.reference.clone()
        } else {
            self.id.as_str().to_string()
        };

        let mut pin_ids = BTreeSet::new();
        let mut pin_numbers = BTreeSet::new();
        for (index, pin) in self.pins.iter().enumerate() {
            pin.validate(&format!("pins[{index}]"))?;
            if !pin_ids.insert(pin.id.as_str().to_string()) {
                return Err(ValidationError::DuplicatePinId {
                    component: component_key.clone(),
                    pin_id: pin.id.as_str().to_string(),
                });
            }
            if let Some(number) = &pin.number {
                if !pin_numbers.insert(number.clone()) {
                    return Err(ValidationError::DuplicatePinNumber {
                        component: component_key.clone(),
                        number: number.clone(),
                    });
                }
            }
        }

        let mut parameter_names = BTreeSet::new();
        for (index, parameter) in self.parameters.iter().enumerate() {
            parameter.validate(&format!("parameters[{index}]"))?;
            if !parameter_names.insert(parameter.name.clone()) {
                return Err(ValidationError::DuplicateParameterName {
                    component: component_key.clone(),
                    name: parameter.name.clone(),
                });
            }
        }

        for (index, model) in self.models.iter().enumerate() {
            model.validate(&format!("models[{index}]"))?;
        }
        if let Some(symbol) = &self.symbol {
            symbol.validate("symbol")?;
        }
        if let Some(footprint) = &self.footprint {
            footprint.validate("footprint")?;
        }
        for (index, resource) in self.resources_3d.iter().enumerate() {
            resource.validate(&format!("resources_3d[{index}]"))?;
        }

        Ok(())
    }
}
