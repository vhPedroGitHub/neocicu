//! Clipboard: snapshot selected components + placements; paste remaps stable
//! ids (and references for model validity), preserves params, inserts at an
//! offset with snap, produces one atomic batch. No electrical/net changes.
//! Serializable so an app layer can optionally bridge to an OS clipboard.

use std::collections::BTreeMap;

use neocicu_model::history::Command;
use neocicu_model::{Component, ComponentId, Model};
use serde::{Deserialize, Serialize};

use crate::geom::Point;
use crate::ids::{existing_ids, existing_references, fresh_id};
use crate::scene::{Placement, Scene};
use crate::snap::Grid;
use crate::symbol::SymbolDefinition;

/// Paste offset in world mm when pasting at cursor isn't requested.
pub const DEFAULT_PASTE_OFFSET_MM: f32 = 2.0;

/// Captured selection snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clipboard {
    /// Cloned components (params preserved); original ids retained for remap.
    pub components: Vec<Component>,
    /// Original placement per component id.
    pub placements: BTreeMap<ComponentId, Placement>,
    /// Geometry definitions for captured placed symbols, if any.
    #[serde(default)]
    pub symbols: BTreeMap<ComponentId, SymbolDefinition>,
    /// Anchor (selection bounds min) for relative offset on paste.
    pub anchor: Point,
}

/// Result of building a paste: model commands + scene inserts + id remap.
#[derive(Clone, Debug, Default)]
pub struct PastePlan {
    pub commands: Vec<Command>,
    pub scene_inserts: Vec<(ComponentId, Placement)>,
    pub symbol_inserts: Vec<(ComponentId, SymbolDefinition)>,
    /// original id -> new stable id.
    pub id_remap: BTreeMap<ComponentId, ComponentId>,
    /// new ids in paste order (for selecting after paste).
    pub new_ids: Vec<ComponentId>,
}

impl Clipboard {
    /// Capture `ids` from `model` + `scene`. `None` if nothing captured.
    #[must_use]
    pub fn capture(model: &Model, scene: &Scene, ids: &[ComponentId]) -> Option<Self> {
        let mut components = Vec::new();
        let mut placements = BTreeMap::new();
        let mut symbols = BTreeMap::new();
        let mut anchor: Option<Point> = None;
        for id in ids {
            if let Some(component) = model.components.iter().find(|c| &c.id == id) {
                let placement = scene.placement(id);
                anchor = Some(match anchor {
                    Some(a) => {
                        Point::new(a.x.min(placement.position.x), a.y.min(placement.position.y))
                    }
                    None => placement.position,
                });
                components.push(component.clone());
                placements.insert(id.clone(), placement);
                if let Some(symbol) = scene.symbol(id) {
                    symbols.insert(id.clone(), symbol.clone());
                }
            }
        }
        if components.is_empty() {
            return None;
        }
        Some(Self {
            components,
            placements,
            symbols,
            anchor: anchor.unwrap_or(Point::ZERO),
        })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    /// Build a paste plan inserting at `insert_at` (world mm; snapped if grid
    /// snapping on). Relative structure is preserved; `insert_at` is the new
    /// anchor. `offset` adds extra offset (e.g. duplicate offset). New stable
    /// ids + references; params preserved. `existing` = current model ids.
    #[must_use]
    pub fn paste_plan(
        &self,
        model: &Model,
        insert_at: Point,
        offset: Point,
        grid: Grid,
    ) -> PastePlan {
        let mut plan = PastePlan::default();
        let mut taken_ids = existing_ids(model);
        let mut taken_refs = existing_references(model);
        let target_anchor = grid.snap_point(insert_at.add(offset));
        for component in &self.components {
            let original_placement = self
                .placements
                .get(&component.id)
                .copied()
                .unwrap_or_default();
            let rel = original_placement.position.sub(self.anchor);
            let new_pos = grid.snap_point(target_anchor.add(rel));
            // stable id remap
            let base = component.id.as_str();
            let new_id = fresh_id(&taken_ids, &format!("{base}-copy"));
            taken_ids.insert(new_id.as_str().to_string());
            // reference must stay unique + valid
            let new_ref =
                crate::ids::unique_reference_with_taken(&taken_refs, &component.reference);
            taken_refs.insert(new_ref.clone());
            let mut new_component = component.clone();
            new_component.id = new_id.clone();
            new_component.reference = new_ref;
            plan.id_remap.insert(component.id.clone(), new_id.clone());
            plan.commands.push(Command::Add(Box::new(new_component)));
            plan.scene_inserts
                .push((new_id.clone(), Placement::at(new_pos)));
            if let Some(symbol) = self.symbols.get(&component.id) {
                plan.symbol_inserts.push((new_id.clone(), symbol.clone()));
            }
            plan.new_ids.push(new_id);
        }
        plan
    }

    /// Serialize to JSON (optional OS clipboard bridge).
    ///
    /// # Errors
    /// `serde_json::Error` on failure.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// Parse from JSON.
    ///
    /// # Errors
    /// `serde_json::Error` on malformed input.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    fn model_with_r1() -> Model {
        let mut m = Model::new("t");
        m.add_component("R1", ComponentKind::Resistor, "1k");
        m
    }

    #[test]
    fn paste_remaps_ids_and_references_and_preserves_params() {
        let mut m = model_with_r1();
        // give R1 a parameter to verify preservation
        m.components[0].value = "4k7".to_string();
        let mut scene = Scene::new();
        scene.sync_with_model(&m);
        scene.set_position(ComponentId::from("R1"), Point::new(10.0, 10.0));
        let clip = Clipboard::capture(&m, &scene, &[ComponentId::from("R1")]).unwrap();
        let plan = clip.paste_plan(
            &m,
            Point::new(10.0, 10.0),
            Point::new(DEFAULT_PASTE_OFFSET_MM, 0.0),
            Grid::default(),
        );
        assert_eq!(plan.commands.len(), 1);
        let Command::Add(component) = &plan.commands[0] else {
            panic!()
        };
        assert_ne!(component.id, ComponentId::from("R1"));
        assert_ne!(component.reference, "R1");
        assert_eq!(component.value, "4k7");
        assert_eq!(component.kind, ComponentKind::Resistor);
        // remap recorded
        assert_eq!(
            plan.id_remap.get(&ComponentId::from("R1")),
            Some(&component.id)
        );
    }

    #[test]
    fn paste_preserves_relative_structure() {
        let mut m = Model::new("t");
        m.add_component("R1", ComponentKind::Resistor, "1k");
        m.add_component("R2", ComponentKind::Resistor, "1k");
        let mut scene = Scene::new();
        scene.sync_with_model(&m);
        scene.set_position(ComponentId::from("R1"), Point::new(0.0, 0.0));
        scene.set_position(ComponentId::from("R2"), Point::new(20.0, 0.0));
        let ids = vec![ComponentId::from("R1"), ComponentId::from("R2")];
        let clip = Clipboard::capture(&m, &scene, &ids).unwrap();
        let grid = Grid {
            snap_enabled: false,
            ..Grid::default()
        };
        let plan = clip.paste_plan(&m, Point::new(100.0, 100.0), Point::ZERO, grid);
        // relative offset of 20 preserved
        let p1 = plan
            .scene_inserts
            .iter()
            .find(|(id, _)| id == &plan.new_ids[0])
            .unwrap()
            .1
            .position;
        let p2 = plan
            .scene_inserts
            .iter()
            .find(|(id, _)| id == &plan.new_ids[1])
            .unwrap()
            .1
            .position;
        assert!((p2.x - p1.x - 20.0).abs() < 1e-3);
        assert!((p1.x - 100.0).abs() < 1e-3, "anchor to insert_at");
    }

    #[test]
    fn json_roundtrip() {
        let m = model_with_r1();
        let mut scene = Scene::new();
        scene.sync_with_model(&m);
        let clip = Clipboard::capture(&m, &scene, &[ComponentId::from("R1")]).unwrap();
        let json = clip.to_json().unwrap();
        let back = Clipboard::from_json(&json).unwrap();
        assert_eq!(clip, back);
    }
}
