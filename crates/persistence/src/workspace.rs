use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::Path;

use neocicu_model::{Component, ComponentId};
use serde::{Deserialize, Serialize};

use super::{
    decode_project, encode_document, overwrite_document, read_document, Document, Error, Project,
};

/// File containing the schematic and assembly metadata in a workspace directory.
pub const WORKSPACE_FILE: &str = "project.ncic-workspace";
const WORKSPACE_FORMAT: &str = "neocicu-workspace/1";

/// One component occurrence qualified by its instance path from the root sheet.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Occurrence {
    pub path: Vec<String>,
    pub component: ComponentId,
}

/// Assembly overrides for a named variant. Other occurrences remain populated.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssemblyVariant {
    pub unpopulated: BTreeSet<Occurrence>,
}

/// One populated component in the selected assembly.
#[derive(Debug, Clone, PartialEq)]
pub struct AssemblyComponent<'a> {
    pub occurrence: Occurrence,
    pub component: &'a Component,
    pub group: Option<&'a str>,
}

/// A hierarchical source project with BOM grouping and assembly variants.
#[derive(Debug, Clone)]
pub struct Workspace {
    pub project: Project,
    pub variants: BTreeMap<String, AssemblyVariant>,
    pub bom_groups: BTreeMap<String, BTreeSet<Occurrence>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceDocument<P, V, G> {
    format: String,
    project: P,
    variants: V,
    bom_groups: G,
}

impl Workspace {
    /// Use a standalone .ncic design as the workspace's source project.
    pub fn new(project: Project) -> Self {
        Self {
            project,
            variants: BTreeMap::new(),
            bom_groups: BTreeMap::new(),
        }
    }

    /// Load the fixed manifest from an existing workspace directory.
    pub fn load(directory: impl AsRef<Path>) -> Result<Self, Error> {
        let bytes = read_document(File::open(directory.as_ref().join(WORKSPACE_FILE))?)?;
        let document: WorkspaceDocument<Box<serde_json::value::RawValue>, _, _> =
            serde_json::from_slice(&bytes)?;
        if document.format != WORKSPACE_FORMAT {
            return Err(Error::UnsupportedFormat(document.format));
        }
        let project = decode_project(document.project.get().as_bytes())?;
        let workspace = Self {
            project,
            variants: document.variants,
            bom_groups: document.bom_groups,
        };
        workspace.validate_assembly()?;
        Ok(workspace)
    }

    /// Write the whole workspace as one replacement in an existing directory.
    pub fn save(&self, directory: impl AsRef<Path>) -> Result<(), Error> {
        self.project.validate()?;
        self.validate_assembly()?;
        let document = WorkspaceDocument {
            format: WORKSPACE_FORMAT.into(),
            project: Document::from(&self.project),
            variants: &self.variants,
            bom_groups: &self.bom_groups,
        };
        let bytes = encode_document(&document)?;
        overwrite_document(&directory.as_ref().join(WORKSPACE_FILE), &bytes)
    }

    /// Return populated occurrences with their BOM groups, in instance and ID order.
    /// Passing `None` selects the baseline with every occurrence populated.
    pub fn assembly(&self, variant: Option<&str>) -> Result<Vec<AssemblyComponent<'_>>, Error> {
        self.project.validate()?;
        let (components, groups) = self.assembly_data()?;
        let variant = variant
            .map(|name| {
                self.variants
                    .get(name)
                    .ok_or_else(|| Error::Invalid(format!("unknown variant {name:?}")))
            })
            .transpose()?;
        Ok(components
            .into_iter()
            .filter(|(occurrence, _)| {
                !variant.is_some_and(|variant| variant.unpopulated.contains(occurrence))
            })
            .map(|(occurrence, component)| AssemblyComponent {
                group: groups.get(&occurrence).copied(),
                occurrence,
                component,
            })
            .collect())
    }

    fn validate_assembly(&self) -> Result<(), Error> {
        self.assembly_data().map(|_| ())
    }

    fn assembly_data(&self) -> Result<AssemblyData<'_>, Error> {
        let flat = self
            .project
            .design
            .flatten(&self.project.root)
            .map_err(|error| Error::Invalid(error.to_string()))?;
        let components: BTreeMap<_, _> = flat
            .components()
            .iter()
            .map(|(id, &component)| {
                (
                    Occurrence {
                        path: id.path.clone(),
                        component: id.local.clone(),
                    },
                    component,
                )
            })
            .collect();
        let check = |name: &str, members: &BTreeSet<Occurrence>| {
            if name.trim().is_empty() {
                return Err(Error::Invalid("blank variant or BOM group name".into()));
            }
            for member in members {
                if !components.contains_key(member) {
                    return Err(Error::Invalid(format!(
                        "{name:?} references unknown occurrence {member:?}"
                    )));
                }
            }
            Ok(())
        };

        for (name, variant) in &self.variants {
            check(name, &variant.unpopulated)?;
        }
        let mut groups = BTreeMap::new();
        for (name, members) in &self.bom_groups {
            check(name, members)?;
            for member in members {
                if groups.insert(member.clone(), name.as_str()).is_some() {
                    return Err(Error::Invalid(format!(
                        "occurrence {member:?} belongs to more than one BOM group"
                    )));
                }
            }
        }
        Ok((components, groups))
    }
}

type AssemblyData<'a> = (
    BTreeMap<Occurrence, &'a Component>,
    BTreeMap<Occurrence, &'a str>,
);
