//! Uniform-grid spatial index over component bounds for culling + hit-test.
//! Rebuild only when the model/scene changes (dirty flag is app-side); query
//! per frame. Deterministic.

use std::collections::BTreeMap;

use neocicu_model::{ComponentId, Model};

use crate::geom::Rect;
use crate::layout::component_bounds_with_symbol;
use crate::scene::Scene;

/// Uniform-grid index mapping cell -> component ids.
#[derive(Clone, Debug, Default)]
pub struct SpatialIndex {
    cell_size_mm: f32,
    cells: BTreeMap<(i32, i32), Vec<ComponentId>>,
    bounds: BTreeMap<ComponentId, Rect>,
    model_order: BTreeMap<ComponentId, usize>,
    /// Cell size used at build.
    built_cell_size_mm: f32,
}

impl SpatialIndex {
    #[must_use]
    pub fn new(cell_size_mm: f32) -> Self {
        Self {
            cell_size_mm: if cell_size_mm > 0.0 {
                cell_size_mm
            } else {
                16.0
            },
            cells: BTreeMap::new(),
            bounds: BTreeMap::new(),
            model_order: BTreeMap::new(),
            built_cell_size_mm: 0.0,
        }
    }

    /// Rebuild from model + scene. `O(n)`.
    pub fn rebuild(&mut self, model: &Model, scene: &Scene) {
        self.cells.clear();
        self.bounds.clear();
        self.model_order.clear();
        let cell = self.cell_size_mm;
        for (order, component) in model.components.iter().enumerate() {
            let b = component_bounds_with_symbol(
                component,
                scene.placement(&component.id),
                scene.symbol(&component.id),
            );
            self.bounds.insert(component.id.clone(), b);
            self.model_order.insert(component.id.clone(), order);
            let (x0, y0) = cell_of(b.min, cell);
            let (x1, y1) = cell_of(b.max, cell);
            for cx in x0..=x1 {
                for cy in y0..=y1 {
                    self.cells
                        .entry((cx, cy))
                        .or_default()
                        .push(component.id.clone());
                }
            }
        }
        self.built_cell_size_mm = cell;
    }

    /// Component ids whose bounds intersect `rect` (culled query). Sorted,
    /// de-duplicated.
    #[must_use]
    pub fn query_rect(&self, rect: Rect) -> Vec<ComponentId> {
        self.query_ids(rect).into_iter().collect()
    }

    /// Model-vector indices intersecting `rect`, in stable painter order.
    /// Indices are valid until the next rebuild (keyed by scene/model version).
    #[must_use]
    pub fn query_rect_indices(&self, rect: Rect) -> Vec<usize> {
        let mut out: Vec<_> = self
            .query_ids(rect)
            .into_iter()
            .filter_map(|id| self.model_order.get(&id).copied())
            .collect();
        out.sort_unstable();
        out
    }

    /// Model-vector index for a stable component ID.
    #[must_use]
    pub fn model_index(&self, id: &ComponentId) -> Option<usize> {
        self.model_order.get(id).copied()
    }

    fn query_ids(&self, rect: Rect) -> std::collections::BTreeSet<ComponentId> {
        let cell = self.cell_size_mm;
        let mut out = std::collections::BTreeSet::new();
        let (x0, y0) = cell_of(rect.min, cell);
        let (x1, y1) = cell_of(rect.max, cell);
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                if let Some(ids) = self.cells.get(&(cx, cy)) {
                    for id in ids {
                        if let Some(b) = self.bounds.get(id) {
                            if b.intersects(rect) {
                                out.insert(id.clone());
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// All indexed component ids.
    #[must_use]
    pub fn all_ids(&self) -> Vec<ComponentId> {
        self.bounds.keys().cloned().collect()
    }

    /// Bounds for `id`.
    #[must_use]
    pub fn bounds(&self, id: &ComponentId) -> Option<Rect> {
        self.bounds.get(id).copied()
    }

    /// Union of all bounds (for fit-to-content). `None` if empty.
    #[must_use]
    pub fn content_bounds(&self) -> Option<Rect> {
        Rect::union_all(self.bounds.values().copied())
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bounds.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bounds.is_empty()
    }
}

fn cell_of(p: crate::geom::Point, cell: f32) -> (i32, i32) {
    ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;
    use crate::scene::Scene;
    use neocicu_model::{ComponentId, ComponentKind};

    #[test]
    fn culls_offscreen() {
        let mut model = Model::new("t");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        model.add_component("R2", ComponentKind::Resistor, "1k");
        let mut scene = Scene::new();
        scene.sync_with_model(&model);
        scene.set_position(ComponentId::from("R1"), Point::new(0.0, 0.0));
        scene.set_position(ComponentId::from("R2"), Point::new(10000.0, 10000.0));
        let mut idx = SpatialIndex::new(16.0);
        idx.rebuild(&model, &scene);
        let visible = idx.query_rect(Rect::from_corners(
            Point::new(-50.0, -50.0),
            Point::new(50.0, 50.0),
        ));
        assert_eq!(visible, vec![ComponentId::from("R1")]);
        assert!(idx.content_bounds().is_some());
        assert_eq!(idx.len(), 2);
    }

    #[test]
    fn visible_indices_follow_model_order_not_component_id_order() {
        let mut model = Model::new("t");
        model.add_component("R2", ComponentKind::Resistor, "1k");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        let mut scene = Scene::new();
        scene.sync_with_model(&model);
        let mut idx = SpatialIndex::new(16.0);
        idx.rebuild(&model, &scene);
        let indices = idx.query_rect_indices(Rect::from_corners(
            Point::new(-50.0, -50.0),
            Point::new(50.0, 50.0),
        ));
        assert_eq!(indices, vec![0, 1]);
        assert_eq!(
            idx.model_index(&model.components[0].id),
            Some(0),
            "the cached lookup must point at the model item, not lexical ID order"
        );
    }
}
