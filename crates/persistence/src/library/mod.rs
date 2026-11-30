//! Resolve project and global library assets without opening files implicitly.

mod kicad;
mod spice;

pub use kicad::{import_kicad_footprint, import_kicad_symbols};
pub use spice::import_spice;

use std::collections::{btree_map::Entry, BTreeMap};
use std::io::Read;

use neocicu_model::library::{Bundle, DocumentationRef};
use neocicu_model::source::{FileSourceRef, SourceSpec, Waveform};
use neocicu_model::source_evaluator::{EvaluationError, PreparedWaveform, MAX_CSV_BYTES};
use neocicu_model::{FootprintRef, ModelKind, ModelRef, Resource3DRef, SymbolRef, ValidationError};
use thiserror::Error;

/// Maximum size of one imported text file, in bytes.
pub const MAX_IMPORT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Project,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetKind {
    Symbol,
    Footprint,
    Model3d,
    Spice,
    Documentation,
    Waveform,
}

/// Stored source data. Neither registration nor resolution executes content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asset {
    KicadSymbol(String),
    KicadFootprint(String),
    Model3d {
        format: String,
        contents: Vec<u8>,
    },
    Spice(String),
    /// Inert documentation text (for example a datasheet excerpt). The
    /// catalog stores text only; it does not fetch or open document paths.
    Documentation(String),
    /// Raw waveform CSV supplied explicitly by the caller.
    WaveformCsv(Vec<u8>),
}

impl Asset {
    pub const fn kind(&self) -> AssetKind {
        match self {
            Self::KicadSymbol(_) => AssetKind::Symbol,
            Self::KicadFootprint(_) => AssetKind::Footprint,
            Self::Model3d { .. } => AssetKind::Model3d,
            Self::Spice(_) => AssetKind::Spice,
            Self::Documentation(_) => AssetKind::Documentation,
            Self::WaveformCsv(_) => AssetKind::Waveform,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedAsset {
    pub name: String,
    pub asset: Asset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection<'a> {
    pub kind: AssetKind,
    pub name: &'a str,
    pub namespace: Option<&'a str>,
    /// An exact version label, never a floating range.
    pub version: Option<&'a str>,
}

impl<'a> Selection<'a> {
    /// Select the symbol named by a component's [`SymbolRef`].
    pub fn symbol(reference: &'a SymbolRef, version: Option<&'a str>) -> Self {
        Self {
            kind: AssetKind::Symbol,
            name: reference.name.as_str(),
            namespace: reference.library.as_deref(),
            version,
        }
    }

    /// Select the footprint named by a component's [`FootprintRef`].
    pub fn footprint(reference: &'a FootprintRef, version: Option<&'a str>) -> Self {
        Self {
            kind: AssetKind::Footprint,
            name: reference.name.as_str(),
            namespace: reference.library.as_deref(),
            version,
        }
    }

    /// Select the 3D resource named by a component's [`Resource3DRef`].
    ///
    /// The format hint on the reference is informational; the catalog keys
    /// 3D assets by name only. Callers should check
    /// `Asset::Model3d`'s `format` after resolution when the format matters.
    pub fn model_3d(reference: &'a Resource3DRef, version: Option<&'a str>) -> Self {
        Self {
            kind: AssetKind::Model3d,
            name: reference.name.as_str(),
            namespace: reference.library.as_deref(),
            version,
        }
    }

    /// Select the SPICE model named by a component's [`ModelRef`].
    ///
    /// Returns [`Error::Invalid`] for non-SPICE model kinds: the catalog has
    /// no asset kind for behavioral, microcontroller or custom models.
    pub fn spice_model(reference: &'a ModelRef, version: Option<&'a str>) -> Result<Self, Error> {
        if !matches!(reference.kind, ModelKind::Spice) {
            return Err(Error::Invalid(
                "model reference is not a SPICE model".into(),
            ));
        }
        Ok(Self {
            kind: AssetKind::Spice,
            name: reference.name.as_str(),
            namespace: reference.library.as_deref(),
            version,
        })
    }

    /// Select the documentation named by a component's [`DocumentationRef`].
    pub fn documentation(reference: &'a DocumentationRef, version: Option<&'a str>) -> Self {
        Self {
            kind: AssetKind::Documentation,
            name: reference.name.as_str(),
            namespace: reference.library.as_deref(),
            version,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved<'a> {
    pub scope: Scope,
    pub namespace: &'a str,
    pub version: &'a str,
    pub asset: &'a Asset,
}

/// Every artifact referenced by a [`Bundle`], resolved at one release.
///
/// Optional bundle fields produce empty results here. Every present field was
/// found with the bundle's exact version label; resolution fails as a whole if
/// any reference is missing or ambiguous.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBundle<'a> {
    pub symbol: Option<Resolved<'a>>,
    pub footprint: Option<Resolved<'a>>,
    pub resources_3d: Vec<Resolved<'a>>,
    pub spice: Vec<Resolved<'a>>,
    pub documentation: Vec<Resolved<'a>>,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("library I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("library source is not UTF-8")]
    Encoding(#[from] std::string::FromUtf8Error),
    #[error("library source exceeds {MAX_IMPORT_BYTES} bytes")]
    TooLarge,
    #[error("invalid library: {0}")]
    Invalid(String),
    #[error("invalid component bundle: {0}")]
    InvalidBundle(#[from] ValidationError),
    #[error("invalid waveform source: {0}")]
    InvalidWaveform(#[from] EvaluationError),
    #[error("duplicate library asset: {0}")]
    Duplicate(String),
    #[error("library asset was not found: {0}")]
    Missing(String),
    #[error("library asset matches multiple releases; pin an exact namespace or version: {0}")]
    Ambiguous(String),
}

type ReleaseKey = (Scope, String, String);
type AssetKey = (AssetKind, String);

#[derive(Debug, Default)]
pub struct Catalog {
    releases: BTreeMap<ReleaseKey, BTreeMap<AssetKey, Asset>>,
}

impl Catalog {
    /// Register one set of assets. Failing validation leaves the catalog unchanged.
    pub fn register(
        &mut self,
        scope: Scope,
        namespace: impl Into<String>,
        version: impl Into<String>,
        assets: impl IntoIterator<Item = NamedAsset>,
    ) -> Result<(), Error> {
        let key = (scope, namespace.into(), version.into());
        if key.1.trim().is_empty() || key.2.trim().is_empty() {
            return Err(Error::Invalid("blank namespace or version".into()));
        }
        let mut staged = BTreeMap::new();
        for NamedAsset { name, asset } in assets {
            if name.trim().is_empty() {
                return Err(Error::Invalid("blank asset name".into()));
            }
            if matches!(&asset, Asset::WaveformCsv(bytes) if bytes.len() > MAX_CSV_BYTES) {
                return Err(EvaluationError::LimitExceeded.into());
            }
            let kind = asset.kind();
            let id = (kind, lookup_name(kind, &name));
            if self.releases.get(&key).is_some_and(|r| r.contains_key(&id)) {
                return Err(Error::Duplicate(name));
            }
            match staged.entry(id) {
                Entry::Occupied(_) => return Err(Error::Duplicate(name)),
                Entry::Vacant(entry) => entry.insert(asset),
            };
        }
        self.releases.entry(key).or_default().append(&mut staged);
        Ok(())
    }

    /// Resolve at project scope first, falling back to global scope only if no
    /// project entry matches. Ambiguous matches within one scope are errors.
    pub fn resolve(&self, selection: Selection<'_>) -> Result<Resolved<'_>, Error> {
        let id = (selection.kind, lookup_name(selection.kind, selection.name));
        for scope in [Scope::Project, Scope::Global] {
            let mut matches = self
                .releases
                .iter()
                .filter_map(|((s, namespace, version), r)| {
                    if *s != scope
                        || selection.namespace.is_some_and(|n| n != namespace)
                        || selection.version.is_some_and(|v| v != version)
                    {
                        return None;
                    }
                    r.get(&id).map(|asset| Resolved {
                        scope,
                        namespace,
                        version,
                        asset,
                    })
                });
            if let Some(found) = matches.next() {
                if matches.next().is_some() {
                    return Err(Error::Ambiguous(selection.name.into()));
                }
                return Ok(found);
            }
        }
        Err(Error::Missing(selection.name.into()))
    }

    /// Resolve and prepare a file-driven source at its exact catalog version.
    /// Project assets shadow global assets as with other catalog lookups.
    pub fn prepare_waveform(&self, source: &SourceSpec) -> Result<PreparedWaveform, Error> {
        source.validate("source")?;
        let Waveform::FileDriven(waveform) = &source.waveform else {
            return Err(Error::Invalid("expected a file-driven source".into()));
        };
        let bytes = self.waveform_bytes(&waveform.file)?;
        Ok(PreparedWaveform::from_csv(
            &waveform.file,
            source.quantity,
            bytes,
        )?)
    }

    /// Resolve raw bytes by exact version, leaving content validation to the
    /// waveform parser.
    pub fn waveform_bytes(&self, reference: &FileSourceRef) -> Result<&[u8], Error> {
        reference.validate("waveform")?;
        let asset = self.resolve(Selection {
            kind: AssetKind::Waveform,
            name: &reference.name,
            namespace: reference.library.as_deref(),
            version: Some(&reference.version),
        })?;
        let Asset::WaveformCsv(bytes) = asset.asset else {
            return Err(Error::Invalid("expected a waveform CSV asset".into()));
        };
        Ok(bytes)
    }

    /// Resolve all artifacts named by a component bundle.
    ///
    /// The bundle's `version` is passed as an exact version to every lookup,
    /// reusing [`Catalog::resolve`] so project shadowing and ambiguity rules
    /// stay identical. Validation runs first: a bundle with a blank release or
    /// a non-SPICE model entry cannot be partially resolved.
    ///
    /// # Errors
    /// [`Error::InvalidBundle`] for a structurally invalid bundle, or the
    /// underlying [`enum@Error`] from the first missing/ambiguous asset.
    pub fn resolve_bundle<'a>(&'a self, bundle: &'a Bundle) -> Result<ResolvedBundle<'a>, Error> {
        bundle.validate()?;
        let version = Some(bundle.version.as_str());
        let symbol = match &bundle.symbol {
            Some(reference) => Some(self.resolve(Selection::symbol(reference, version))?),
            None => None,
        };
        let footprint = match &bundle.footprint {
            Some(reference) => Some(self.resolve(Selection::footprint(reference, version))?),
            None => None,
        };
        let resources_3d = bundle
            .resources_3d
            .iter()
            .map(|reference| self.resolve(Selection::model_3d(reference, version)))
            .collect::<Result<Vec<_>, _>>()?;
        let spice = bundle
            .spice
            .iter()
            .map(|reference| self.resolve(Selection::spice_model(reference, version)?))
            .collect::<Result<Vec<_>, _>>()?;
        let documentation = bundle
            .documentation
            .iter()
            .map(|reference| self.resolve(Selection::documentation(reference, version)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ResolvedBundle {
            symbol,
            footprint,
            resources_3d,
            spice,
            documentation,
        })
    }
}

fn lookup_name(kind: AssetKind, name: &str) -> String {
    if kind == AssetKind::Spice {
        name.to_ascii_lowercase()
    } else {
        name.into()
    }
}

fn read_source(reader: impl Read) -> Result<String, Error> {
    let mut data = Vec::new();
    reader
        .take((MAX_IMPORT_BYTES + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() > MAX_IMPORT_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(String::from_utf8(data)?)
}
