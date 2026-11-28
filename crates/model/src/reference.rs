//! References to models, symbols, footprints, and 3D resources.
//!
//! References are **links, not content**: a stable name/id plus an optional
//! library/namespace. Nothing here is loaded from disk (no persistence in
//! T-110), resolved against a catalog, or validated for existence. No
//! third-party catalog is bundled; `library` is just a free-form namespace
//! string that persistence resolves via `neocicu_persistence::library`. This
//! crate itself performs no catalog lookup. All types are serde-stable
//! `snake_case`, `#[non_exhaustive]`, and round-trip.

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;

/// Kind of external model referenced by [`ModelRef`].
///
/// Serde vocabulary is stable `snake_case`; `#[non_exhaustive]`. Unknown
/// kinds are expressed with [`ModelKind::Custom`] (serde
/// `{"custom": "name"}`); an unknown bare variant name is rejected on read.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ModelKind {
    /// SPICE-style device/subcircuit model. Concrete SPICE handling is
    /// sim-core + T-111/T-112; this is only a reference.
    Spice,
    /// Behavioral / algorithmic model.
    Behavioral,
    /// Microcontroller model / firmware target. Reference only; no firmware
    /// loading here (see crate `mcu`).
    Microcontroller,
    /// Unknown or unspecified model kind.
    #[default]
    Other,
    /// User-defined model kind name.
    Custom(String),
}

impl ModelKind {
    /// Stable serde name (for `Custom`, the inner name).
    pub fn name(&self) -> &str {
        match self {
            Self::Spice => "spice",
            Self::Behavioral => "behavioral",
            Self::Microcontroller => "microcontroller",
            Self::Other => "other",
            Self::Custom(name) => name,
        }
    }
}

/// Reference to an external model attached to a component ("model attach").
///
/// T-110 does not embed or evaluate model contents. `name` identifies the
/// model; `library` names the library it lives in; `kind` classifies it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelRef {
    /// Model name / identifier (e.g. `1N4148`, `D`, `BC547`).
    pub name: String,
    /// Optional model library / namespace. Not a bundled catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// Kind of model.
    #[serde(default)]
    pub kind: ModelKind,
}

impl ModelRef {
    /// Reference a model by name with kind [`ModelKind::Spice`].
    pub fn spice(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            library: None,
            kind: ModelKind::Spice,
        }
    }

    /// General constructor.
    pub fn new(name: impl Into<String>, kind: ModelKind) -> Self {
        Self {
            name: name.into(),
            library: None,
            kind,
        }
    }

    /// Builder: set library / namespace.
    pub fn with_library(mut self, library: impl Into<String>) -> Self {
        self.library = Some(library.into());
        self
    }

    /// Structural validation (non-empty `name` / `library`; nothing resolved).
    ///
    /// # Errors
    /// [`ValidationError::EmptyField`] if `name` or `library` is empty.
    pub fn validate(&self, field_prefix: &str) -> Result<(), ValidationError> {
        validate_non_empty(field_prefix, "name", &self.name)?;
        if let Some(library) = &self.library {
            validate_non_empty(field_prefix, "library", library)?;
        }
        Ok(())
    }
}

/// Reference to a schematic symbol.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SymbolRef {
    /// Symbol name / identifier.
    pub name: String,
    /// Optional symbol library / namespace. Not a bundled catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
}

impl SymbolRef {
    /// Reference a symbol by name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            library: None,
        }
    }

    /// Builder: set library / namespace.
    pub fn with_library(mut self, library: impl Into<String>) -> Self {
        self.library = Some(library.into());
        self
    }

    /// Structural validation (non-empty `name` / `library`; nothing resolved).
    ///
    /// # Errors
    /// [`ValidationError::EmptyField`] if `name` or `library` is empty.
    pub fn validate(&self, field_prefix: &str) -> Result<(), ValidationError> {
        validate_non_empty(field_prefix, "name", &self.name)?;
        if let Some(library) = &self.library {
            validate_non_empty(field_prefix, "library", library)?;
        }
        Ok(())
    }
}

/// Reference to a PCB footprint.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FootprintRef {
    /// Footprint name / identifier.
    pub name: String,
    /// Optional footprint library / namespace. Not a bundled catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
}

impl FootprintRef {
    /// Reference a footprint by name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            library: None,
        }
    }

    /// Builder: set library / namespace.
    pub fn with_library(mut self, library: impl Into<String>) -> Self {
        self.library = Some(library.into());
        self
    }

    /// Structural validation (non-empty `name` / `library`; nothing resolved).
    ///
    /// # Errors
    /// [`ValidationError::EmptyField`] if `name` or `library` is empty.
    pub fn validate(&self, field_prefix: &str) -> Result<(), ValidationError> {
        validate_non_empty(field_prefix, "name", &self.name)?;
        if let Some(library) = &self.library {
            validate_non_empty(field_prefix, "library", library)?;
        }
        Ok(())
    }
}

/// Reference to a 3D resource (mesh / solid model) for the component.
///
/// T-110 does not load or render it; crate `d3` and persistence handle that.
/// `name` is a stable resource id/path; `format` is informational (e.g.
/// `"step"`, `"stp"`, `"wrl"`, `"gltf"`, `"3mf"`); `library` optional.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Resource3DRef {
    /// Resource name / identifier / path. Not loaded here.
    pub name: String,
    /// Optional library / namespace. Not a bundled catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// Optional resource format hint. Informational only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

impl Resource3DRef {
    /// Reference a 3D resource by name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            library: None,
            format: None,
        }
    }

    /// Builder: set format hint.
    pub fn with_format(mut self, format: impl Into<String>) -> Self {
        self.format = Some(format.into());
        self
    }

    /// Builder: set library / namespace.
    pub fn with_library(mut self, library: impl Into<String>) -> Self {
        self.library = Some(library.into());
        self
    }

    /// Structural validation (non-empty `name` / `library` / `format`).
    ///
    /// # Errors
    /// [`ValidationError::EmptyField`] if `name`, `library`, or `format` is empty.
    pub fn validate(&self, field_prefix: &str) -> Result<(), ValidationError> {
        validate_non_empty(field_prefix, "name", &self.name)?;
        if let Some(library) = &self.library {
            validate_non_empty(field_prefix, "library", library)?;
        }
        if let Some(format) = &self.format {
            validate_non_empty(field_prefix, "format", format)?;
        }
        Ok(())
    }
}

fn validate_non_empty(field_prefix: &str, field: &str, value: &str) -> Result<(), ValidationError> {
    if value.trim().is_empty() {
        return Err(ValidationError::EmptyField {
            field: format!("{field_prefix}.{field}"),
        });
    }
    Ok(())
}
