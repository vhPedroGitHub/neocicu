//! Serializable multi-sheet schematic document and hierarchy operations.

use std::collections::BTreeMap;

use neocicu_model::netlist::{Design, FlatNetlist, NetlistError, Sheet};
use neocicu_model::Model;
use serde::{Deserialize, Serialize};

use crate::Scene;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SchematicDocument {
    pub root_sheet: String,
    pub active_sheet: String,
    pub design: Design,
    pub scenes: BTreeMap<String, Scene>,
}

impl SchematicDocument {
    pub fn new(root_id: impl Into<String>, model: Model) -> Self {
        let root_id = root_id.into();
        let sheet = Sheet {
            model: model.clone(),
            ..Sheet::default()
        };
        let mut design = Design::default();
        design.sheets.insert(root_id.clone(), sheet);
        let mut scene = Scene::default();
        scene.sync_with_model(&model);
        Self {
            root_sheet: root_id.clone(),
            active_sheet: root_id.clone(),
            design,
            scenes: BTreeMap::from([(root_id.clone(), scene)]),
        }
    }

    pub fn add_sheet(&mut self, id: impl Into<String>, model: Model) -> Result<(), DocumentError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(DocumentError::EmptySheetId);
        }
        if self.design.sheets.contains_key(&id) {
            return Err(DocumentError::DuplicateSheet(id));
        }
        let mut scene = Scene::default();
        scene.sync_with_model(&model);
        self.design.sheets.insert(
            id.clone(),
            Sheet {
                model,
                ..Sheet::default()
            },
        );
        self.scenes.insert(id.clone(), scene);
        Ok(())
    }

    /// Link a component instance in `parent` to a reusable child sheet.
    pub fn instantiate(
        &mut self,
        parent: &str,
        component_id: &str,
        child: &str,
    ) -> Result<(), DocumentError> {
        if !self.design.sheets.contains_key(child) {
            return Err(DocumentError::MissingSheet(child.into()));
        }
        let sheet = self
            .design
            .sheets
            .get_mut(parent)
            .ok_or_else(|| DocumentError::MissingSheet(parent.into()))?;
        if !sheet
            .model
            .components
            .iter()
            .any(|component| component.id.as_str() == component_id)
        {
            return Err(DocumentError::MissingComponent(component_id.into()));
        }
        sheet.instances.insert(component_id.into(), child.into());
        Ok(())
    }

    pub fn activate(&mut self, sheet_id: &str) -> Result<(), DocumentError> {
        if !self.design.sheets.contains_key(sheet_id) {
            return Err(DocumentError::MissingSheet(sheet_id.into()));
        }
        self.active_sheet = sheet_id.into();
        Ok(())
    }

    pub fn flatten(&self) -> Result<FlatNetlist<'_>, DocumentError> {
        if !self.design.sheets.contains_key(&self.root_sheet) {
            return Err(DocumentError::MissingSheet(self.root_sheet.clone()));
        }
        self.design
            .flatten(&self.root_sheet)
            .map_err(DocumentError::Netlist)
    }
}

#[derive(Debug)]
pub enum DocumentError {
    EmptySheetId,
    DuplicateSheet(String),
    MissingSheet(String),
    MissingComponent(String),
    Netlist(NetlistError),
}
