//! Categorized, searchable component bundles.
//!
//! This module is the **model-level structure** of the component library: a
//! stable taxonomy, metadata search, and a [`Bundle`] that groups the external
//! references needed to place a component. It never opens files, imports vendor
//! data, or resolves a reference. `neocicu_persistence::library` owns those
//! concerns and can resolve a [`Bundle`] through its versioned catalog.
//!
//! No numeric device parameters or datasheet values live here. A bundle names
//! artifacts that other crates interpret. Its optional [`crate::source::SourceSpec`]
//! carries caller-supplied waveform descriptors, but evaluates none of them.

use std::collections::{btree_map::Entry, BTreeMap};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::ValidationError;
use crate::source::SourceSpec;
use crate::{ComponentKind, FootprintRef, ModelKind, ModelRef, Resource3DRef, SymbolRef};

/// Coarse categories used to browse the component library.
///
/// Categories are serde-stable `snake_case` names. The enum is
/// `#[non_exhaustive]`; unknown input names read as [`Category::Other`], so a
/// newer catalog can be opened by older readers without failing. Categories
/// classify discovery only: they do not imply electrical behavior or
/// simulation parameters.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Category {
    /// Resistors, capacitors, inductors and other passive parts.
    Passive,
    /// Diodes and transistors.
    Semiconductor,
    /// Linear and mixed-signal ICs that are not a whole MCU.
    IntegratedCircuit,
    /// Microcontrollers and firmware targets.
    Microcontroller,
    /// Sources, regulators and power conversion parts.
    Power,
    /// Connectors, sockets and terminals.
    Connector,
    /// Anything not covered by a dedicated category, including unknown input.
    #[default]
    #[serde(other)]
    Other,
}

impl Category {
    /// All known categories, in stable display order.
    pub const ALL: [Self; 7] = [
        Self::Passive,
        Self::Semiconductor,
        Self::IntegratedCircuit,
        Self::Microcontroller,
        Self::Power,
        Self::Connector,
        Self::Other,
    ];

    /// Stable serde name of this category.
    pub fn serde_name(self) -> &'static str {
        match self {
            Self::Passive => "passive",
            Self::Semiconductor => "semiconductor",
            Self::IntegratedCircuit => "integrated_circuit",
            Self::Microcontroller => "microcontroller",
            Self::Power => "power",
            Self::Connector => "connector",
            Self::Other => "other",
        }
    }
}

impl From<ComponentKind> for Category {
    /// Default browsing category for a placed component kind.
    ///
    /// This is a presentation aid. A [`Bundle`] carries its own category and
    /// is the authority for library browsing.
    fn from(kind: ComponentKind) -> Self {
        match kind {
            ComponentKind::Resistor | ComponentKind::Capacitor | ComponentKind::Inductor => {
                Self::Passive
            }
            ComponentKind::Diode
            | ComponentKind::BjtNpn
            | ComponentKind::BjtPnp
            | ComponentKind::MosfetN
            | ComponentKind::MosfetP => Self::Semiconductor,
            ComponentKind::OpAmp | ComponentKind::LogicGate => Self::IntegratedCircuit,
            ComponentKind::Microcontroller => Self::Microcontroller,
            ComponentKind::VoltageSource | ComponentKind::CurrentSource => Self::Power,
            ComponentKind::Connector => Self::Connector,
            ComponentKind::Other => Self::Other,
        }
    }
}

/// Reference to a documentation asset in a library namespace.
///
/// Like the other reference types, this is a stable name plus an optional
/// namespace. Contents are stored and resolved by the persistence catalog.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocumentationRef {
    /// Documentation name / identifier.
    pub name: String,
    /// Optional documentation library / namespace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
}

impl DocumentationRef {
    /// Reference documentation by name.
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

/// A versioned bundle of the external artifacts for one component.
///
/// Asset fields are optional because a real component may not have every
/// artifact. When present, each reference names an asset in the persistence
/// catalog; [`Bundle::version`] is the exact release label used to resolve all
/// of them. The bundle stores no asset bodies and no device parameters; an
/// optional source description records waveform shape and file provenance
/// without evaluating or simulating it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    /// Stable bundle identifier, unique within a [`ComponentLibrary`].
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Browsing category.
    #[serde(default)]
    pub category: Category,
    /// Exact catalog release label for every referenced asset.
    #[serde(default)]
    pub version: String,
    /// Short human-readable description.
    #[serde(default)]
    pub description: String,
    /// Optional structural source / stimulus description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceSpec>,
    /// Additional search terms.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Schematic symbol, when one is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<SymbolRef>,
    /// PCB footprint, when one is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<FootprintRef>,
    /// Optional 3D resources.
    #[serde(default)]
    pub resources_3d: Vec<Resource3DRef>,
    /// SPICE models. Every entry must use [`ModelKind::Spice`].
    #[serde(default)]
    pub spice: Vec<ModelRef>,
    /// Datasheets, application notes and other documentation.
    #[serde(default)]
    pub documentation: Vec<DocumentationRef>,
}

impl Bundle {
    /// Create an empty bundle for a release.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        category: Category,
        version: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            category,
            version: version.into(),
            description: String::new(),
            source: None,
            keywords: Vec::new(),
            symbol: None,
            footprint: None,
            resources_3d: Vec::new(),
            spice: Vec::new(),
            documentation: Vec::new(),
        }
    }

    /// Builder: set the description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Builder: attach a structural source / stimulus description.
    pub fn with_source(mut self, source: SourceSpec) -> Self {
        self.source = Some(source);
        self
    }

    /// Builder: add one search keyword.
    pub fn with_keyword(mut self, keyword: impl Into<String>) -> Self {
        self.keywords.push(keyword.into());
        self
    }

    /// Builder: replace all search keywords.
    pub fn with_keywords(mut self, keywords: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    /// Builder: set the schematic symbol.
    pub fn with_symbol(mut self, symbol: SymbolRef) -> Self {
        self.symbol = Some(symbol);
        self
    }

    /// Builder: set the PCB footprint.
    pub fn with_footprint(mut self, footprint: FootprintRef) -> Self {
        self.footprint = Some(footprint);
        self
    }

    /// Builder: add a 3D resource.
    pub fn with_resource_3d(mut self, resource: Resource3DRef) -> Self {
        self.resources_3d.push(resource);
        self
    }

    /// Builder: add a SPICE model.
    pub fn with_spice(mut self, model: ModelRef) -> Self {
        self.spice.push(model);
        self
    }

    /// Builder: add a documentation reference.
    pub fn with_documentation(mut self, documentation: DocumentationRef) -> Self {
        self.documentation.push(documentation);
        self
    }

    /// Lowercased text matched by [`Bundle::matches`].
    ///
    /// Includes metadata, reference names and source descriptor terms, never
    /// asset contents. The exact release label, reference libraries, 3D format
    /// hints, waveform kind and file provenance are included so users can
    /// search by the namespace, release or format they already know.
    pub fn search_text(&self) -> String {
        let mut parts = vec![
            self.id.clone(),
            self.name.clone(),
            self.category.serde_name().to_string(),
            self.version.clone(),
            self.description.clone(),
        ];
        if let Some(source) = &self.source {
            parts.extend(source.search_terms());
        }
        parts.extend(self.keywords.iter().cloned());
        if let Some(symbol) = &self.symbol {
            push_reference(&mut parts, &symbol.name, symbol.library.as_deref());
        }
        if let Some(footprint) = &self.footprint {
            push_reference(&mut parts, &footprint.name, footprint.library.as_deref());
        }
        for resource in &self.resources_3d {
            push_reference(&mut parts, &resource.name, resource.library.as_deref());
            if let Some(format) = &resource.format {
                parts.push(format.clone());
            }
        }
        for model in &self.spice {
            push_reference(&mut parts, &model.name, model.library.as_deref());
        }
        for document in &self.documentation {
            push_reference(&mut parts, &document.name, document.library.as_deref());
        }
        parts.join(" ").to_lowercase()
    }

    /// Whether this bundle satisfies a search query.
    ///
    /// All whitespace-separated terms must occur in [`Bundle::search_text`].
    /// An empty text matches everything; a category filter is exact.
    pub fn matches(&self, query: &SearchQuery) -> bool {
        if let Some(category) = query.category {
            if category != self.category {
                return false;
            }
        }
        let text = self.search_text();
        query.tokens().iter().all(|token| text.contains(token))
    }

    /// Structural validation. No reference is resolved here.
    ///
    /// # Errors
    /// Returns the first [`ValidationError`] encountered: blank required
    /// fields, blank keywords, malformed references, an invalid source
    /// descriptor, or a non-SPICE entry in [`Bundle::spice`].
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_non_empty("id", "bundle", &self.id)?;
        if self.id.chars().any(char::is_whitespace) {
            return Err(ValidationError::WhitespaceInField {
                field: "bundle.id".into(),
                value: self.id.clone(),
            });
        }
        validate_non_empty("bundle", "name", &self.name)?;
        validate_non_empty("bundle", "version", &self.version)?;
        if let Some(source) = &self.source {
            source.validate("source")?;
        }
        for (index, keyword) in self.keywords.iter().enumerate() {
            if keyword.trim().is_empty() {
                return Err(ValidationError::EmptyField {
                    field: format!("keywords[{index}]"),
                });
            }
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
        for (index, model) in self.spice.iter().enumerate() {
            model.validate(&format!("spice[{index}]"))?;
            if model.kind != ModelKind::Spice {
                return Err(ValidationError::InvalidField {
                    field: format!("spice[{index}].kind"),
                    reason: "bundle SPICE entries must use ModelKind::Spice".into(),
                });
            }
        }
        for (index, document) in self.documentation.iter().enumerate() {
            document.validate(&format!("documentation[{index}]"))?;
        }
        Ok(())
    }
}

/// A case-insensitive, token-based library search.
///
/// Terms are matched as substrings across [`Bundle::search_text`] and must all
/// be present. An optional category narrows the result before text matching.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchQuery {
    /// Whitespace-separated search terms.
    #[serde(default)]
    pub text: String,
    /// Exact category filter, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<Category>,
}

impl SearchQuery {
    /// Query with text and no category filter.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            category: None,
        }
    }

    /// Builder: restrict results to one category.
    pub fn with_category(mut self, category: Category) -> Self {
        self.category = Some(category);
        self
    }

    /// Lowercased, non-empty search terms.
    pub fn tokens(&self) -> Vec<String> {
        self.text
            .split_whitespace()
            .map(str::to_lowercase)
            .filter(|token| !token.is_empty())
            .collect()
    }
}

/// Errors from maintaining a [`ComponentLibrary`].
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LibraryError {
    /// A bundle failed structural validation.
    #[error("invalid bundle: {0}")]
    Invalid(#[from] ValidationError),
    /// A bundle id was already registered.
    #[error("duplicate bundle id: {0}")]
    Duplicate(String),
}

/// In-memory catalog of component bundles, keyed by stable id.
///
/// Bundles are ordered by id so search results and category listings are
/// deterministic. This container performs no disk I/O and does not resolve
/// asset references.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ComponentLibrary {
    #[serde(default)]
    bundles: BTreeMap<String, Bundle>,
}

impl ComponentLibrary {
    /// Create an empty library.
    pub fn new() -> Self {
        Self::default()
    }

    /// Validate and insert a bundle. Existing bundles are left untouched on error.
    ///
    /// # Errors
    /// [`LibraryError::Invalid`] if the bundle fails validation, or
    /// [`LibraryError::Duplicate`] if its id is already present.
    pub fn insert(&mut self, bundle: Bundle) -> Result<(), LibraryError> {
        bundle.validate()?;
        match self.bundles.entry(bundle.id.clone()) {
            Entry::Occupied(_) => Err(LibraryError::Duplicate(bundle.id)),
            Entry::Vacant(entry) => {
                entry.insert(bundle);
                Ok(())
            }
        }
    }

    /// Look up a bundle by stable id.
    pub fn get(&self, id: &str) -> Option<&Bundle> {
        self.bundles.get(id)
    }

    /// Remove and return a bundle by stable id.
    pub fn remove(&mut self, id: &str) -> Option<Bundle> {
        self.bundles.remove(id)
    }

    /// All bundles, ordered by id.
    pub fn bundles(&self) -> impl Iterator<Item = &Bundle> {
        self.bundles.values()
    }

    /// Number of registered bundles.
    pub fn len(&self) -> usize {
        self.bundles.len()
    }

    /// Whether the library has no bundles.
    pub fn is_empty(&self) -> bool {
        self.bundles.is_empty()
    }

    /// Counts per category, including categories with no bundles.
    pub fn categories(&self) -> BTreeMap<Category, usize> {
        let mut counts = BTreeMap::new();
        for category in Category::ALL {
            counts.insert(category, 0);
        }
        for bundle in self.bundles.values() {
            *counts.entry(bundle.category).or_insert(0) += 1;
        }
        counts
    }

    /// Bundles in one category, ordered by id.
    pub fn in_category(&self, category: Category) -> Vec<&Bundle> {
        self.bundles
            .values()
            .filter(|bundle| bundle.category == category)
            .collect()
    }

    /// Bundles carrying a structural source description, ordered by id.
    pub fn sources(&self) -> Vec<&Bundle> {
        self.bundles
            .values()
            .filter(|bundle| bundle.source.is_some())
            .collect()
    }

    /// Source bundles matching a query, ordered by id.
    ///
    /// Uses the same term and category rules as [`ComponentLibrary::search`].
    pub fn search_sources(&self, query: &SearchQuery) -> Vec<&Bundle> {
        self.bundles
            .values()
            .filter(|bundle| bundle.source.is_some() && bundle.matches(query))
            .collect()
    }

    /// Bundles matching a query, ordered by id.
    pub fn search(&self, query: &SearchQuery) -> Vec<&Bundle> {
        self.bundles
            .values()
            .filter(|bundle| bundle.matches(query))
            .collect()
    }

    /// Structural validation of every registered bundle.
    ///
    /// # Errors
    /// Returns the first [`ValidationError`] encountered.
    pub fn validate(&self) -> Result<(), ValidationError> {
        for bundle in self.bundles.values() {
            bundle.validate()?;
        }
        Ok(())
    }
}

fn push_reference(parts: &mut Vec<String>, name: &str, library: Option<&str>) {
    parts.push(name.to_string());
    if let Some(library) = library {
        parts.push(library.to_string());
    }
}

pub(crate) fn validate_non_empty(
    prefix: &str,
    field: &str,
    value: &str,
) -> Result<(), ValidationError> {
    if value.trim().is_empty() {
        return Err(ValidationError::EmptyField {
            field: if prefix.is_empty() {
                field.to_string()
            } else {
                format!("{prefix}.{field}")
            },
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resistor_bundle() -> Bundle {
        Bundle::new("R_0603", "Resistor 0603", Category::Passive, "v1")
            .with_description("Chip resistor")
            .with_keyword("smd")
            .with_symbol(SymbolRef::new("R").with_library("Device"))
            .with_footprint(FootprintRef::new("R_0603").with_library("Resistor_SMD"))
            .with_resource_3d(
                Resource3DRef::new("R_0603.step")
                    .with_library("3d")
                    .with_format("step"),
            )
            .with_spice(ModelRef::spice("R").with_library("standard"))
            .with_documentation(DocumentationRef::new("R_0603.pdf").with_library("docs"))
    }

    #[test]
    fn bundle_holds_all_artifact_references() {
        let bundle = resistor_bundle();
        bundle.validate().unwrap();
        assert_eq!(bundle.symbol.unwrap().name, "R");
        assert_eq!(bundle.footprint.unwrap().name, "R_0603");
        assert_eq!(bundle.resources_3d[0].format.as_deref(), Some("step"));
        assert_eq!(bundle.spice[0].kind, ModelKind::Spice);
        assert_eq!(bundle.documentation[0].name, "R_0603.pdf");
    }

    #[test]
    fn query_terms_are_case_insensitive_and_combined() {
        let bundle = resistor_bundle();
        let query = SearchQuery::new("  CHIP  0603 ").with_category(Category::Passive);
        assert!(bundle.matches(&query));
        assert!(!bundle.matches(&SearchQuery::new("chip missing")));
        assert!(!bundle.matches(&SearchQuery::new("chip").with_category(Category::Connector)));
        assert!(bundle.matches(&SearchQuery::default()));
    }

    #[test]
    fn library_browses_categories_and_returns_stable_search_order() {
        let mut library = ComponentLibrary::new();
        library
            .insert(Bundle::new("u2", "MCU", Category::Microcontroller, "v1"))
            .unwrap();
        library.insert(resistor_bundle()).unwrap();
        library
            .insert(Bundle::new("d1", "Diode", Category::Semiconductor, "v1"))
            .unwrap();

        let counts = library.categories();
        assert_eq!(counts[&Category::Passive], 1);
        assert_eq!(counts[&Category::Microcontroller], 1);
        assert_eq!(counts[&Category::Connector], 0);
        assert_eq!(counts.len(), Category::ALL.len());
        assert_eq!(library.in_category(Category::Passive)[0].id, "R_0603");

        let ids: Vec<_> = library
            .search(&SearchQuery::new("v1"))
            .iter()
            .map(|bundle| bundle.id.as_str())
            .collect();
        assert_eq!(ids, ["R_0603", "d1", "u2"]);
    }

    #[test]
    fn invalid_or_duplicate_inserts_leave_library_unchanged() {
        let mut library = ComponentLibrary::new();
        library.insert(resistor_bundle()).unwrap();
        assert!(matches!(
            library.insert(resistor_bundle()),
            Err(LibraryError::Duplicate(_))
        ));
        let mut invalid = Bundle::new("bad id", "Bad", Category::Other, "v1");
        assert!(matches!(
            library.insert(invalid.clone()),
            Err(LibraryError::Invalid(
                ValidationError::WhitespaceInField { .. }
            ))
        ));
        invalid.id = "bad".into();
        invalid
            .spice
            .push(ModelRef::new("counter", ModelKind::Behavioral));
        assert!(matches!(
            library.insert(invalid),
            Err(LibraryError::Invalid(ValidationError::InvalidField { .. }))
        ));
        assert_eq!(library.len(), 1);
        assert!(library.validate().is_ok());
    }
}
