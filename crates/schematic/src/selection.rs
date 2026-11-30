//! Selection set keyed by stable [`ComponentId`]. Deterministic order.

use std::collections::BTreeSet;

use neocicu_model::{ComponentId, Model};

use crate::scene::Scene;

/// Ordered set of selected component ids.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    ids: BTreeSet<ComponentId>,
}

impl Selection {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    #[must_use]
    pub fn contains(&self, id: &ComponentId) -> bool {
        self.ids.contains(id)
    }

    #[must_use]
    pub fn is_single(&self) -> bool {
        self.ids.len() == 1
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }

    pub fn insert(&mut self, id: ComponentId) {
        self.ids.insert(id);
    }

    pub fn remove(&mut self, id: &ComponentId) {
        self.ids.remove(id);
    }

    /// Toggle membership (Ctrl/Cmd+click).
    pub fn toggle(&mut self, id: ComponentId) {
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
    }

    /// Add without removing (Shift+click).
    pub fn add(&mut self, id: ComponentId) {
        self.ids.insert(id);
    }

    pub fn retain_live(&mut self, model: &Model) {
        let live: BTreeSet<&ComponentId> = model.components.iter().map(|c| &c.id).collect();
        self.ids.retain(|id| live.contains(id));
    }

    pub fn select_all(&mut self, model: &Model) {
        self.ids = model.components.iter().map(|c| c.id.clone()).collect();
    }

    /// Set exactly `ids`.
    pub fn set<I: IntoIterator<Item = ComponentId>>(&mut self, ids: I) {
        self.ids = ids.into_iter().collect();
    }

    /// Union `ids` into the selection.
    pub fn extend<I: IntoIterator<Item = ComponentId>>(&mut self, ids: I) {
        self.ids.extend(ids);
    }

    /// Sorted ids.
    #[must_use]
    pub fn ids(&self) -> Vec<ComponentId> {
        self.ids.iter().cloned().collect()
    }

    /// Selected components' placements… (bounds helper lives in `align`).
    #[must_use]
    pub fn scene_selected_positions(
        &self,
        scene: &Scene,
    ) -> Vec<(ComponentId, crate::geom::Point)> {
        self.ids
            .iter()
            .map(|id| (id.clone(), scene.position(id)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    #[test]
    fn toggle_and_add() {
        let mut sel = Selection::new();
        let a = ComponentId::from("a");
        sel.toggle(a.clone());
        assert!(sel.contains(&a));
        sel.toggle(a.clone());
        assert!(!sel.contains(&a));
        sel.add(a.clone());
        sel.add(a.clone());
        assert_eq!(sel.len(), 1);
    }

    #[test]
    fn select_all_and_prune() {
        let mut model = Model::new("t");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        model.add_component("R2", ComponentKind::Resistor, "1k");
        let mut sel = Selection::new();
        sel.select_all(&model);
        assert_eq!(sel.len(), 2);
        model.components.pop();
        sel.retain_live(&model);
        assert_eq!(sel.len(), 1);
    }
}
