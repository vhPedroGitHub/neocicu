//! Typed parameters with units.
//!
//! T-110 defines *typed* parameter values plus a stable [`Unit`] vocabulary.
//! It does **not** implement SI prefix parsing, engineering notation, RKM
//! notation, expression evaluation, or unit-safe arithmetic: that is T-111.
//!
//! The T-111 contract on top of this module is:
//! - `Parameter::name` is the stable reference key an expression will use.
//! - [`ParameterValue::Number`] holds a bare `f64` in `unit`; T-111 parses
//!   SPICE-style strings (`"1k"`, `"4k7"`, `"100n"`, `"1e-6"`, ...) into a
//!   `Number` plus `Unit`, and evaluates expressions producing typed values.
//! - [`Unit`] is the dimension vocabulary T-111 checks unit safety against;
//!   [`Unit::Dimensionless`] means no physical unit, and [`Unit::Custom`]
//!   carries a user-defined unit name T-111 may treat as opaque.
//! - No expression syntax is accepted or stored here; a parameter value is
//!   always a concrete typed scalar in T-110.

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;

/// Physical unit attached to a numeric [`Parameter`].
///
/// Serde vocabulary is stable `snake_case`; `#[non_exhaustive]`. Unknown
/// unit names on read are an error rather than silently mapped; user-defined
/// units use [`Unit::Custom`]. Unit *prefixes* (milli/micro/kilo...) are not
/// part of the unit; SI prefixes are T-111.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Unit {
    /// No physical unit. Required for non-numeric values and plain numbers.
    #[default]
    Dimensionless,
    /// Percent (`%`); a numeric value expressed in hundredths.
    Percent,
    /// Electrical resistance, ohm (`Ω`).
    Ohm,
    /// Electrical conductance, siemens (`S`).
    Siemens,
    /// Capacitance, farad (`F`).
    Farad,
    /// Inductance, henry (`H`).
    Henry,
    /// Electric potential, volt (`V`).
    Volt,
    /// Electric current, ampere (`A`).
    Ampere,
    /// Electric charge, coulomb (`C`).
    Coulomb,
    /// Power, watt (`W`).
    Watt,
    /// Energy, joule (`J`).
    Joule,
    /// Time, second (`s`).
    Second,
    /// Frequency, hertz (`Hz`).
    Hertz,
    /// Thermodynamic temperature, kelvin (`K`).
    Kelvin,
    /// Celsius temperature (`°C`). Offset scale; unit safety is T-111.
    Celsius,
    /// Length, meter (`m`).
    Meter,
    /// Mass, kilogram (`kg`).
    Kilogram,
    /// Plane angle, radian (`rad`).
    Radian,
    /// Plane angle, degree (`°`).
    Degree,
    /// User-defined unit name. Opaque to this crate; T-111 may treat it as
    /// its own dimension.
    Custom(String),
}

impl Unit {
    /// Stable serde name (for `Custom`, the inner name).
    pub fn name(&self) -> &str {
        match self {
            Self::Dimensionless => "dimensionless",
            Self::Percent => "percent",
            Self::Ohm => "ohm",
            Self::Siemens => "siemens",
            Self::Farad => "farad",
            Self::Henry => "henry",
            Self::Volt => "volt",
            Self::Ampere => "ampere",
            Self::Coulomb => "coulomb",
            Self::Watt => "watt",
            Self::Joule => "joule",
            Self::Second => "second",
            Self::Hertz => "hertz",
            Self::Kelvin => "kelvin",
            Self::Celsius => "celsius",
            Self::Meter => "meter",
            Self::Kilogram => "kilogram",
            Self::Radian => "radian",
            Self::Degree => "degree",
            Self::Custom(name) => name,
        }
    }

    /// Conventional short symbol for display (not part of the serde contract).
    pub fn symbol(&self) -> &str {
        match self {
            Self::Dimensionless => "",
            Self::Percent => "%",
            Self::Ohm => "Ω",
            Self::Siemens => "S",
            Self::Farad => "F",
            Self::Henry => "H",
            Self::Volt => "V",
            Self::Ampere => "A",
            Self::Coulomb => "C",
            Self::Watt => "W",
            Self::Joule => "J",
            Self::Second => "s",
            Self::Hertz => "Hz",
            Self::Kelvin => "K",
            Self::Celsius => "°C",
            Self::Meter => "m",
            Self::Kilogram => "kg",
            Self::Radian => "rad",
            Self::Degree => "°",
            Self::Custom(name) => name,
        }
    }

    /// Whether this is [`Unit::Dimensionless`].
    pub fn is_dimensionless(&self) -> bool {
        matches!(self, Self::Dimensionless)
    }
}

/// A concrete, typed parameter value.
///
/// No expressions in T-110. Serde vocabulary is stable `snake_case`.
/// Numeric values must be finite; see [`Parameter::validate`].
/// `#[non_exhaustive]` so T-111 can add expression variants without a
/// breaking change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ParameterValue {
    /// Real-valued scalar. Unit lives on the [`Parameter`].
    Number(f64),
    /// Integer scalar. Unit lives on the [`Parameter`].
    Integer(i64),
    /// Boolean flag. Cannot carry a unit.
    Boolean(bool),
    /// Free-form text. Cannot carry a unit.
    Text(String),
}

impl ParameterValue {
    /// Stable serde tag name of this variant.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Number(_) => "number",
            Self::Integer(_) => "integer",
            Self::Boolean(_) => "boolean",
            Self::Text(_) => "text",
        }
    }

    /// Whether this value kind can carry a physical [`Unit`].
    pub fn is_numeric(&self) -> bool {
        matches!(self, Self::Number(_) | Self::Integer(_))
    }

    /// Numeric value as `f64`, if numeric.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(v) => Some(*v),
            Self::Integer(v) => Some(*v as f64),
            _ => None,
        }
    }
}

/// A named, typed parameter with a unit.
///
/// `name` is the stable parameter identifier within the component (and the
/// reference key T-111 expressions will resolve). Serde output is stable
/// `snake_case`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    /// Stable parameter name (e.g. `resistance`, `vth`, `model_lib`).
    pub name: String,
    /// Concrete typed value.
    pub value: ParameterValue,
    /// Physical unit; [`Unit::Dimensionless`] when none / not applicable.
    #[serde(default)]
    pub unit: Unit,
    /// Optional human-readable description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl Parameter {
    /// Construct a parameter.
    pub fn new(name: impl Into<String>, value: ParameterValue, unit: Unit) -> Self {
        Self {
            name: name.into(),
            value,
            unit,
            description: None,
        }
    }

    /// Construct a dimensionless numeric parameter.
    pub fn number(name: impl Into<String>, value: f64) -> Self {
        Self::new(name, ParameterValue::Number(value), Unit::Dimensionless)
    }

    /// Construct a numeric parameter with a unit.
    pub fn quantity(name: impl Into<String>, value: f64, unit: Unit) -> Self {
        Self::new(name, ParameterValue::Number(value), unit)
    }

    /// Builder: attach a description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Structural validation. Uniqueness of `name` within a component is
    /// checked by [`crate::Component::validate`].
    ///
    /// # Errors
    /// - [`ValidationError::EmptyField`] if `name` is empty/whitespace.
    /// - [`ValidationError::NonFiniteNumber`] if a numeric value is `NaN`/inf.
    /// - [`ValidationError::UnitNotAllowed`] if a unit is attached to a
    ///   non-numeric value, or `name` on [`Unit::Custom`] is empty.
    pub fn validate(&self, field_prefix: &str) -> Result<(), ValidationError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ValidationError::EmptyField {
                field: format!("{field_prefix}.name"),
            });
        }
        if self.name.chars().any(char::is_whitespace) {
            return Err(ValidationError::WhitespaceInField {
                field: format!("{field_prefix}.name"),
                value: self.name.clone(),
            });
        }
        match &self.value {
            ParameterValue::Number(v) => {
                if !v.is_finite() {
                    return Err(ValidationError::NonFiniteNumber {
                        field: format!("{field_prefix}.value"),
                    });
                }
            }
            ParameterValue::Integer(_) => {}
            ParameterValue::Boolean(_) | ParameterValue::Text(_) => {
                if !self.unit.is_dimensionless() {
                    return Err(ValidationError::UnitNotAllowed {
                        field: format!("{field_prefix}.unit"),
                        kind: self.value.kind_name().to_string(),
                        unit: self.unit.name().to_string(),
                    });
                }
            }
        }
        if let Unit::Custom(unit_name) = &self.unit {
            if unit_name.trim().is_empty() {
                return Err(ValidationError::EmptyField {
                    field: format!("{field_prefix}.unit"),
                });
            }
        }
        Ok(())
    }
}
