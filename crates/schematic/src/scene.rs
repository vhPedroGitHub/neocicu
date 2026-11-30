//! Schematic scene: per-component placement keyed by stable [`ComponentId`].
//!
//! `neocicu-model` stores no coordinates; placement lives here in the
//! schematic layer. Component *identity* and electrical data stay in the
//! model; this struct only records where each component sits on the sheet.

use std::collections::BTreeMap;

use neocicu_model::{ComponentId, Model};
use serde::{Deserialize, Serialize};

use crate::geom::Point;
use crate::symbol::SymbolDefinition;
use crate::wiring::WiringGraph;

/// Where a component sits on the sheet. Origin = placement position; the
/// symbol bounding box is derived in [`crate::layout`]. No resize in T-201.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// World position of the component origin, in mm.
    pub position: Point,
}

impl Placement {
    #[must_use]
    pub const fn at(position: Point) -> Self {
        Self { position }
    }
}

/// Placement table keyed by stable component id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Placement per component id. Ids not present are treated as origin.
    pub placements: BTreeMap<ComponentId, Placement>,
    /// Symbol geometry snapshots bound to component identities.
    #[serde(default)]
    pub symbols: BTreeMap<ComponentId, SymbolDefinition>,
    /// Electrical routes and declarations for this sheet.
    #[serde(default)]
    pub wiring: WiringGraph,
}

impl Scene {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Placement for `id`, defaulting to origin.
    #[must_use]
    pub fn placement(&self, id: &ComponentId) -> Placement {
        self.placements.get(id).copied().unwrap_or_default()
    }

    /// Position for `id`, defaulting to origin.
    #[must_use]
    pub fn position(&self, id: &ComponentId) -> Point {
        self.placement(id).position
    }

    pub fn set_position(&mut self, id: ComponentId, position: Point) {
        self.placements.insert(id, Placement::at(position));
    }

    pub fn insert(&mut self, id: ComponentId, placement: Placement) {
        self.placements.insert(id, placement);
    }

    pub fn set_symbol(&mut self, id: ComponentId, symbol: SymbolDefinition) {
        self.symbols.insert(id, symbol);
    }

    pub fn symbol(&self, id: &ComponentId) -> Option<&SymbolDefinition> {
        self.symbols.get(id)
    }

    pub fn remove(&mut self, id: &ComponentId) -> Option<Placement> {
        self.symbols.remove(id);
        self.placements.remove(id)
    }

    /// Drop placements for ids no longer in `model`; add origin placement for
    /// model components missing one. Keeps scene and model keyed consistently.
    pub fn sync_with_model(&mut self, model: &Model) {
        let live: std::collections::BTreeSet<&ComponentId> =
            model.components.iter().map(|c| &c.id).collect();
        self.placements.retain(|id, _| live.contains(id));
        self.symbols.retain(|id, _| live.contains(id));
        self.wiring.sync_with_model(model);
        for component in &model.components {
            self.placements.entry(component.id.clone()).or_default();
        }
    }

    /// Translate selected components by `delta`.
    pub fn translate(&mut self, ids: &[ComponentId], delta: Point) {
        for id in ids {
            if let Some(placement) = self.placements.get_mut(id) {
                placement.position = placement.position.add(delta);
            } else {
                self.placements.insert(id.clone(), Placement::at(delta));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::{ComponentKind, Model};

    #[test]
    fn sync_prunes_and_seeds() {
        let mut model = Model::new("t");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        model.add_component("C1", ComponentKind::Capacitor, "1n");
        let mut scene = Scene::new();
        scene.set_position(ComponentId::from("R1"), Point::new(5.0, 5.0));
        scene.set_position(ComponentId::from("ghost"), Point::new(9.0, 9.0));
        scene.sync_with_model(&model);
        assert!(!scene.placements.contains_key(&ComponentId::from("ghost")));
        assert_eq!(
            scene.position(&ComponentId::from("R1")),
            Point::new(5.0, 5.0)
        );
        assert_eq!(scene.position(&ComponentId::from("C1")), Point::ZERO);
    }

    #[test]
    fn translate_moves_selected() {
        let mut scene = Scene::new();
        let id = ComponentId::from("R1");
        scene.set_position(id.clone(), Point::new(1.0, 1.0));
        scene.translate(std::slice::from_ref(&id), Point::new(2.0, 3.0));
        assert_eq!(scene.position(&id), Point::new(3.0, 4.0));
    }
}
