//! Pins with stable identifiers.
//!
//! T-110 only models a component's pins; wiring pins together into nets is
//! T-112. The identity contract for T-112 is: within one [`crate::Component`],
//! [`Pin::id`] is unique and **stable** — it is never renumbered when pins are
//! reordered, renamed, or added. A net can therefore refer to a pin as the
//! pair `(component id, pin id)`. Physical package numbering lives in
//! [`Pin::number`] and is *not* identity.

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;

/// Stable pin identifier within one component.
///
/// Never renumbered. Two pins in the same component must not share an id;
/// across components ids may repeat (identity is `(component, pin)`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PinId(String);

impl PinId {
    /// Create a pin id. Validation of non-emptiness happens in
    /// [`Pin::validate`]; this constructor does not reject empty strings.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the identifier as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume into the inner string.
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl std::fmt::Display for PinId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for PinId {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for PinId {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

impl Default for PinId {
    fn default() -> Self {
        Self::new("")
    }
}

/// Electrical type of a pin.
///
/// Serde vocabulary is stable `snake_case`; `#[non_exhaustive]`. T-112 uses
/// this for net classification; T-110 does not infer connectivity. Unknown
/// variants deserialize to [`PinKind::Unspecified`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PinKind {
    /// Passive terminal (resistor, capacitor, ...).
    Passive,
    /// Signal input.
    Input,
    /// Signal output.
    Output,
    /// Bidirectional signal.
    Bidirectional,
    /// Power input (draws supply).
    PowerIn,
    /// Power output (drives supply rail).
    PowerOut,
    /// Open-drain / open-collector output.
    OpenDrain,
    /// Tri-state output.
    Tristate,
    /// Explicitly not connected; should be left unwired in T-112.
    NoConnect,
    /// Unknown or unspecified electrical type. Serde fallback for unknown
    /// variant names on read.
    #[default]
    #[serde(other)]
    Unspecified,
}

impl PinKind {
    /// Stable serde name of this kind (matches the serialized form).
    pub fn serde_name(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Passive => "passive",
            Self::Input => "input",
            Self::Output => "output",
            Self::Bidirectional => "bidirectional",
            Self::PowerIn => "power_in",
            Self::PowerOut => "power_out",
            Self::OpenDrain => "open_drain",
            Self::Tristate => "tristate",
            Self::NoConnect => "no_connect",
        }
    }
}

/// A single pin of a component.
///
/// `id` is the stable identifier (see [`PinId`]); `number` is the physical
/// package number and is optional; `name` is a human-readable electrical
/// name. Nothing here describes which net the pin is wired to — that is T-112.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pin {
    /// Stable pin identifier; unique within the component; never renumbered.
    pub id: PinId,
    /// Human-readable electrical name (e.g. `VCC`, `GPIO0`, `A`, `1`).
    /// May be empty; [`Pin::display_name`] falls back to `id`.
    #[serde(default)]
    pub name: String,
    /// Physical package pin number, if any (e.g. `"1"`, `"B7"`). Not identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// Electrical type.
    #[serde(default)]
    pub kind: PinKind,
    /// Optional human-readable description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl Pin {
    /// Create a pin with a stable id and electrical kind; `name` defaults to
    /// the id, `number`/`description` unset.
    pub fn new(id: impl Into<PinId>, kind: PinKind) -> Self {
        let id = id.into();
        Self {
            name: id.as_str().to_string(),
            id,
            number: None,
            kind,
            description: None,
        }
    }

    /// Builder: set human-readable name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Builder: set physical package pin number.
    pub fn with_number(mut self, number: impl Into<String>) -> Self {
        self.number = Some(number.into());
        self
    }

    /// Builder: set description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Name to show a user: `name` if non-empty, else `id`.
    pub fn display_name(&self) -> &str {
        if self.name.is_empty() {
            self.id.as_str()
        } else {
            &self.name
        }
    }

    /// Structural validation. Uniqueness across pins is checked by
    /// [`crate::Component::validate`].
    ///
    /// # Errors
    /// [`ValidationError::EmptyField`] if `id` is empty/whitespace, or
    /// `number`/`name`-adjacent fields are inconsistent (empty `number`).
    pub fn validate(&self, field_prefix: &str) -> Result<(), ValidationError> {
        if self.id.as_str().trim().is_empty() {
            return Err(ValidationError::EmptyField {
                field: format!("{field_prefix}.id"),
            });
        }
        if self.id.as_str().chars().any(char::is_whitespace) {
            return Err(ValidationError::WhitespaceInField {
                field: format!("{field_prefix}.id"),
                value: self.id.as_str().to_string(),
            });
        }
        if let Some(number) = &self.number {
            if number.trim().is_empty() {
                return Err(ValidationError::EmptyField {
                    field: format!("{field_prefix}.number"),
                });
            }
        }
        Ok(())
    }
}
