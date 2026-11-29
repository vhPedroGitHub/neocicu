//! Validation errors for the component schema.
//!
//! [`crate::Component::validate`], [`crate::Pin::validate`],
//! [`crate::Parameter::validate`] and [`crate::Model::validate`] return
//! [`ValidationError`]. These checks are structural only: they never evaluate
//! expressions, resolve references against a catalog, or read from disk.

use thiserror::Error;

/// A structural problem found while validating a component schema value.
///
/// Validation is intentionally independent of name resolution: a
/// [`crate::ModelRef`], [`crate::SymbolRef`], [`crate::FootprintRef`] or
/// [`crate::Resource3DRef`] that points at an unknown external resource is
/// *not* a validation error here; resolving references is a later task.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ValidationError {
    /// `schema_version` is `0` or newer than [`crate::COMPONENT_SCHEMA_VERSION`].
    #[error("schema version {found} is not supported (this crate supports 1..={supported})")]
    UnsupportedSchemaVersion {
        /// Version found in the document.
        found: u32,
        /// Highest version this crate understands.
        supported: u32,
    },

    /// A required string field is empty or whitespace-only.
    #[error("field `{field}` must not be empty")]
    EmptyField {
        /// Dotted path of the offending field, e.g. `pins[2].id`.
        field: String,
    },

    /// A field that must not contain whitespace does contain whitespace.
    #[error("field `{field}` must not contain whitespace: {value:?}")]
    WhitespaceInField {
        /// Dotted path of the offending field.
        field: String,
        /// Offending value.
        value: String,
    },

    /// Two pins in one component share the same stable [`crate::PinId`].
    #[error("duplicate pin id `{pin_id}` in component `{component}`")]
    DuplicatePinId {
        /// Component the duplicate was found in.
        component: String,
        /// Repeated pin identifier.
        pin_id: String,
    },

    /// Two pins in one component share the same physical pin number.
    #[error("duplicate pin number `{number}` in component `{component}`")]
    DuplicatePinNumber {
        /// Component the duplicate was found in.
        component: String,
        /// Repeated pin number.
        number: String,
    },

    /// Two parameters in one component share the same name.
    #[error("duplicate parameter name `{name}` in component `{component}`")]
    DuplicateParameterName {
        /// Component the duplicate was found in.
        component: String,
        /// Repeated parameter name.
        name: String,
    },

    /// Two components in one model share the same stable [`crate::ComponentId`].
    #[error("duplicate component id `{id}`")]
    DuplicateComponentId {
        /// Repeated component identifier.
        id: String,
    },

    /// Two components in one model share the same reference designator.
    #[error("duplicate component reference `{reference}`")]
    DuplicateComponentReference {
        /// Repeated reference designator.
        reference: String,
    },

    /// A numeric parameter value is `NaN` or infinite.
    #[error("numeric value in field `{field}` must be finite")]
    NonFiniteNumber {
        /// Dotted path of the offending field.
        field: String,
    },

    /// A unit was attached to a value that cannot carry a physical unit.
    #[error("field `{field}` has kind `{kind}` and cannot carry unit `{unit}`")]
    UnitNotAllowed {
        /// Dotted path of the offending field.
        field: String,
        /// Kind of value the unit was attached to.
        kind: String,
        /// Offending unit name.
        unit: String,
    },

    /// A field has a value that is structurally invalid for its type.
    #[error("field `{field}` is invalid: {reason}")]
    InvalidField {
        /// Dotted path of the offending field.
        field: String,
        /// Why the value is not accepted.
        reason: String,
    },
}
