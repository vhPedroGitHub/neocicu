//! Core electronic design model.
//!
//! Source-of-truth data structures shared by schematic, simulation, 3D,
//! persistence, MCP and CLI. Kept dependency-light and `serde`-friendly.
//!
//! # T-110 — versionable component schema
//!
//! This crate defines a **serde-stable, versioned** component contract. The
//! goal is a schema consumers can rely on across versions. Connectivity
//! lives separately in [`netlist`], and expression evaluation in [`units`].
//!
//! ## What is in scope
//!
//! - **Instances** — [`Component`]: a placed component with `reference`
//!   designator, [`ComponentKind`], scaffold `value`, stable [`ComponentId`],
//!   optional `name`, schema version, and everything below.
//! - **Pins with stable identifiers** — [`Pin`] / [`PinId`]: `id` is unique
//!   per component and never renumbered; optional physical `number`, `name`,
//!   and [`PinKind`]. Ordering is presentation only.
//! - **Typed parameters with units** — [`Parameter`]: `name` + [`ParameterValue`]
//!   (`Number`/`Integer`/`Boolean`/`Text`, no expressions in T-110) + [`Unit`].
//! - **References** — [`ModelRef`] ("model attach"), [`SymbolRef`],
//!   [`FootprintRef`], [`Resource3DRef`]: links to external models / symbols /
//!   footprints / 3D resources by stable name + optional library; nothing is
//!   loaded, resolved, or bundled.
//! - **Round-trip with serde** — every type derives `Serialize` + `Deserialize`
//!   with stable `snake_case` names, `#[serde(default)]` on optional/new
//!   fields, `#[non_exhaustive]`, and `Other` serde fallbacks; unknown fields
//!   are ignored on read. Equality is structural.
//! - **Validation** — [`Component::validate`], [`Pin::validate`],
//!   [`Parameter::validate`], [`Model::validate`] returning
//!   [`ValidationError`]. Structural only.
//! - **Scaffold compatibility** — [`Model::new`], [`Model::add_component`],
//!   [`Model::component_count`], [`Model::components`], and `Component`'s
//!   `reference`/`kind`/`value` keep their original behavior; existing
//!   consumers need no changes.
//!
//! ## Out of scope here (do not re-add)
//!
//! The component schema itself stores no connectivity, evaluates no
//! expressions, and performs no disk I/O or catalog lookup.
//!
//! ## Versioning
//!
//! [`COMPONENT_SCHEMA_VERSION`] is the current schema version
//! ([`Component::schema_version`], `1` today). New fields are added with
//! `#[serde(default)]`; new enum variants under `#[non_exhaustive]`;
//! [`ComponentKind::Other`] / [`PinKind::Unspecified`] / [`ModelKind::Other`]
//! are serde fallbacks. A document with `schema_version` newer than
//! [`COMPONENT_SCHEMA_VERSION`] fails [`Component::validate`]. Migration
//! policy and on-disk formats are persistence's job, not this crate's.
//!
//! # API consumed by T-111 (units + SI + expression engine)
//!
//! T-111 builds on, without breaking, these types:
//!
//! - **[`Unit`]** — dimension vocabulary for unit safety. [`Unit::Dimensionless`],
//!   SI-style units ([`Unit::Ohm`], [`Unit::Farad`], [`Unit::Volt`], ...),
//!   [`Unit::Custom`]; stable serde names; `#[non_exhaustive]`. SI prefixes
//!   and unit arithmetic are T-111, not encoded in [`Unit`].
//! - **[`ParameterValue`]** — concrete typed scalars; expression definitions
//!   are kept separately in [`units::Parameters`] without changing serialization.
//! - **[`Parameter`]** — `name` is the stable reference key for expressions;
//!   `value` + `unit` are what T-111 evaluates/type-checks. Numeric values
//!   are required finite. Component `value` scaffold string is raw input for
//!   callers to parse with [`units::evaluate`].
//! - **[`Component::parameter`]** — lookup by stable parameter name.
//! - Parameter *references* across a component graph, and `.param`-style
//!   definitions, are T-111 on top of [`Parameter::name`] +
//!   [`Component::parameters`]; T-110 stores no expression syntax.
//!
//! # API consumed by T-112 (netlist + nets + pins model)
//!
//! [`netlist`] builds net extraction / net classes / hierarchy on, without
//! breaking, these types:
//!
//! - **[`Pin`]** / **[`PinId`]** — stable pin identity; net endpoints are
//!   `(ComponentId, PinId)`. `Pin::number` is package numbering, not
//!   identity; [`PinKind`] classifies electrical type; [`PinKind::NoConnect`]
//!   marks pins that should stay unwired. Pins are not connected in T-110.
//! - **[`ComponentId`]** + **[`Component::reference`]** — stable instance key
//!   for net membership vs. human designator.
//! - **[`Component::pins`]**, **[`Component::pin`]** — pin set per instance.
//! - **[`Model::components`]** — instance source. [`Model::validate`] checks
//!   the broader component schema independently of connectivity.
//! - **[`ModelRef`]**, **[`Component::models`]** — which model a pin-bearing
//!   instance attaches, for later model resolution by consumers.
//!
//! # API consumed by T-450 (component library structure)
//!
//! [`library`] adds a category taxonomy, case-insensitive metadata search and
//! a versioned [`library::Bundle`] grouping symbol, footprint, 3D, SPICE and
//! documentation references. It is structural only: the versioned catalog and
//! all file/import handling remain in `neocicu_persistence::library`, which
//! resolves bundles through the same exact-version API used by components.
//!
//! # API consumed by T-453 (sources, signals and stimuli)
//!
//! [`source`] adds structural [`source::SourceSpec`] metadata to a
//! [`library::Bundle`]: signal quantity, application role, waveform shape, and
//! file provenance for file-driven stimuli. It describes data only; it does not
//! evaluate waveforms, read files, or claim simulated behavior.
//!
//! # T-455 — connectors, switches, relays and protection
//!
//! [`library::DeviceDescriptor`] adds declared functional metadata for
//! connectors, switches, buttons, relays, fuses, TVS, MOV, ESD and breakers:
//! class, orientation, resting contact state and protection intent. It is a
//! browsing/validation structure, not a simulation model; no ratings, curves
//! or simulated electrical behavior are asserted here.

pub mod component;
pub mod error;
pub mod history;
pub mod kind;
pub mod library;
pub mod netlist;
pub mod parameter;
pub mod pin;
pub mod protection;
pub mod reference;
pub mod source;
pub mod source_evaluator;
pub mod units;

pub use component::{Component, ComponentId, COMPONENT_SCHEMA_VERSION};
pub use error::ValidationError;
pub use kind::ComponentKind;
pub use parameter::{Parameter, ParameterValue, Unit};
pub use pin::{Pin, PinId, PinKind};
pub use reference::{FootprintRef, ModelKind, ModelRef, Resource3DRef, SymbolRef};

use serde::{Deserialize, Serialize};

/// A complete design (project) model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// Design name. Defaults to empty.
    #[serde(default)]
    pub name: String,
    /// Placed component instances.
    #[serde(default)]
    pub components: Vec<Component>,
}

impl Model {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            components: Vec::new(),
        }
    }

    /// Add a scaffold-style component.
    ///
    /// Preserves original behavior: builds a [`Component`] with `reference`,
    /// `kind`, `value`, generated stable id (`id` = `reference`), no pins /
    /// parameters / references, current [`COMPONENT_SCHEMA_VERSION`]. Use
    /// [`Model::components`] to mutate or [`Model::add`] to insert a fully
    /// built [`Component`].
    pub fn add_component(&mut self, reference: &str, kind: ComponentKind, value: &str) {
        self.components.push(Component::new(reference, kind, value));
    }

    /// Insert a fully constructed [`Component`].
    pub fn add(&mut self, component: Component) {
        self.components.push(component);
    }

    pub fn component_count(&self) -> usize {
        self.components.len()
    }

    /// Structural validation of every component plus cross-component checks
    /// (unique [`ComponentId`], unique `reference`). See
    /// [`Component::validate`]. Structural only: no reference resolution, no
    /// expression evaluation, no connectivity (T-111 / T-112).
    ///
    /// # Errors
    /// Returns the first [`ValidationError`] encountered.
    pub fn validate(&self) -> Result<(), ValidationError> {
        let mut ids = std::collections::BTreeSet::new();
        let mut references = std::collections::BTreeSet::new();
        for component in &self.components {
            component.validate()?;
            if !ids.insert(component.id.as_str().to_string()) {
                return Err(ValidationError::DuplicateComponentId {
                    id: component.id.as_str().to_string(),
                });
            }
            if !references.insert(component.reference.clone()) {
                return Err(ValidationError::DuplicateComponentReference {
                    reference: component.reference.clone(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_components() {
        let mut m = Model::new("t");
        m.add_component("R1", ComponentKind::Resistor, "1k");
        m.add_component("C1", ComponentKind::Capacitor, "100n");
        assert_eq!(m.component_count(), 2);
        assert_eq!(m.components[0].reference, "R1");
    }

    #[test]
    fn scaffold_component_is_valid() {
        let mut m = Model::new("t");
        m.add_component("R1", ComponentKind::Resistor, "1k");
        assert!(m.validate().is_ok());
        assert_eq!(m.components[0].kind, ComponentKind::Resistor);
        assert_eq!(m.components[0].value, "1k");
    }
}
