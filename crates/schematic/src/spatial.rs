//! Uniform-grid spatial index over component bounds for culling + hit-test.
//! Rebuild only when the model/scene changes (dirty flag is app-side); query
//! per frame. Deterministic.

use std::collections::BTreeMap;

use neocicu_model::{ComponentId, Model};

use crate::geom::Rect;
use crate::layout::component_bounds;
use crate::scene::Scene;

/// Uniform-grid index mapping cell -> component ids.
#[derive(Clone, Debug, Default)]
pub struct SpatialIndex {
    cell_size_mm: f32,
    cells: BTreeMap<(i32, i32), Vec<ComponentId>>,
    bounds: BTreeMap<ComponentId, Rect>,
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
            built_cell_size_mm: 0.0,
        }
    }

    /// Rebuild from model + scene. `O(n)`.
    pub fn rebuild(&mut self, model: &Model, scene: &Scene) {
        self.cells.clear();
        self.bounds.clear();
        let cell = self.cell_size_mm;
        for component in &model.components {
            let b = component_bounds(component, scene.placement(&component.id));
            self.bounds.insert(component.id.clone(), b);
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
        out.into_iter().collect()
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
}
