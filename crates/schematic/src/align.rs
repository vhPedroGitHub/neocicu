//! Align & distribute over multi-selections. Pure geometry; a single call
//! yields all moves so callers commit one undo step. No electrical effect.

use neocicu_model::{ComponentId, Model};

use crate::geom::{Point, Rect};
use crate::layout::component_bounds_with_symbol;
use crate::scene::Scene;

/// Alignment edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignEdge {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
}

/// Distribution axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistributeAxis {
    Horizontal,
    Vertical,
}

/// A move for one component: `(id, new_origin)`.
pub type Move = (ComponentId, Point);

/// Minimum selection size for align.
pub const MIN_ALIGN: usize = 2;
/// Minimum selection size for distribute.
pub const MIN_DISTRIBUTE: usize = 3;

/// Selected component bounds `(id, bounds)` sorted by id; needs >= `min`.
fn selected_bounds(
    scene: &Scene,
    model: &Model,
    ids: &[ComponentId],
    min: usize,
) -> Option<Vec<(ComponentId, Rect)>> {
    if ids.len() < min {
        return None;
    }
    let mut out: Vec<(ComponentId, Rect)> = Vec::new();
    for id in ids {
        let component = model.components.iter().find(|c| &c.id == id)?;
        out.push((
            id.clone(),
            component_bounds_with_symbol(component, scene.placement(id), scene.symbol(id)),
        ));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Some(out)
}

/// Align `ids` to selection bounds on `edge`. `None` if fewer than 2 known ids.
#[must_use]
pub fn align(
    scene: &Scene,
    model: &Model,
    ids: &[ComponentId],
    edge: AlignEdge,
) -> Option<Vec<Move>> {
    let items = selected_bounds(scene, model, ids, MIN_ALIGN)?;
    let bounds = Rect::union_all(items.iter().map(|(_, b)| *b)).expect("non-empty");
    let mut moves = Vec::with_capacity(items.len());
    for (id, b) in items {
        let origin = scene.position(&id);
        let current = match edge {
            AlignEdge::Left => b.min.x,
            AlignEdge::CenterX => b.center().x,
            AlignEdge::Right => b.max.x,
            AlignEdge::Top => b.min.y,
            AlignEdge::CenterY => b.center().y,
            AlignEdge::Bottom => b.max.y,
        };
        let target = match edge {
            AlignEdge::Left => bounds.min.x,
            AlignEdge::CenterX => bounds.center().x,
            AlignEdge::Right => bounds.max.x,
            AlignEdge::Top => bounds.min.y,
            AlignEdge::CenterY => bounds.center().y,
            AlignEdge::Bottom => bounds.max.y,
        };
        let delta = target - current;
        let new_origin = match edge {
            AlignEdge::Left | AlignEdge::CenterX | AlignEdge::Right => {
                Point::new(origin.x + delta, origin.y)
            }
            AlignEdge::Top | AlignEdge::CenterY | AlignEdge::Bottom => {
                Point::new(origin.x, origin.y + delta)
            }
        };
        moves.push((id, new_origin));
    }
    Some(moves)
}

/// Distribute `ids` with equal gaps along `axis`, keeping the outermost two
/// fixed. `None` if fewer than 3 known ids.
#[must_use]
pub fn distribute(
    scene: &Scene,
    model: &Model,
    ids: &[ComponentId],
    axis: DistributeAxis,
) -> Option<Vec<Move>> {
    let mut items = selected_bounds(scene, model, ids, MIN_DISTRIBUTE)?;
    // order by leading edge on the axis
    match axis {
        DistributeAxis::Horizontal => items.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x)),
        DistributeAxis::Vertical => items.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y)),
    }
    let n = items.len();
    let first = &items[0];
    let last = &items[n - 1];
    // total span between outer edges
    let (start, end) = match axis {
        DistributeAxis::Horizontal => (first.1.min.x, last.1.max.x),
        DistributeAxis::Vertical => (first.1.min.y, last.1.max.y),
    };
    let sizes_sum: f32 = items
        .iter()
        .map(|(_, b)| match axis {
            DistributeAxis::Horizontal => b.width(),
            DistributeAxis::Vertical => b.height(),
        })
        .sum();
    let span = (end - start - sizes_sum).max(0.0);
    let gap = span / (n as f32 - 1.0);

    let mut moves = Vec::with_capacity(n);
    let mut cursor = start;
    for (id, b) in items {
        let size = match axis {
            DistributeAxis::Horizontal => b.width(),
            DistributeAxis::Vertical => b.height(),
        };
        let lead = match axis {
            DistributeAxis::Horizontal => b.min.x,
            DistributeAxis::Vertical => b.min.y,
        };
        let origin = scene.position(&id);
        let delta = cursor - lead;
        let new_origin = match axis {
            DistributeAxis::Horizontal => Point::new(origin.x + delta, origin.y),
            DistributeAxis::Vertical => Point::new(origin.x, origin.y + delta),
        };
        moves.push((id, new_origin));
        cursor += size + gap;
    }
    Some(moves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    fn fixture(positions: &[(&str, f32, f32)]) -> (Model, Scene) {
        let mut model = Model::new("t");
        let mut scene = Scene::new();
        for (id, x, y) in positions {
            model.add_component(id, ComponentKind::Other, ""); // no pins, body only
            scene.set_position(ComponentId::from(*id), Point::new(*x, *y));
        }
        scene.sync_with_model(&model);
        // sync keeps our explicit positions
        for (id, x, y) in positions {
            scene.set_position(ComponentId::from(*id), Point::new(*x, *y));
        }
        (model, scene)
    }

    #[test]
    fn align_left_moves_to_min_x() {
        let (model, scene) = fixture(&[("a", 10.0, 0.0), ("b", 30.0, 0.0)]);
        let ids = vec![ComponentId::from("a"), ComponentId::from("b")];
        let moves = align(&scene, &model, &ids, AlignEdge::Left).unwrap();
        // both bodies' left edges to global min left
        let lefts: Vec<f32> = moves.iter().map(|(_, p)| p.x).collect();
        assert!(lefts.iter().all(|x| (*x - lefts[0]).abs() < 1e-4));
    }

    #[test]
    fn align_requires_two() {
        let (model, scene) = fixture(&[("a", 10.0, 0.0)]);
        assert!(align(&scene, &model, &[ComponentId::from("a")], AlignEdge::Left).is_none());
    }

    #[test]
    fn distribute_equal_gaps() {
        let (model, scene) = fixture(&[("a", 0.0, 0.0), ("b", 5.0, 0.0), ("c", 100.0, 0.0)]);
        let ids = vec![
            ComponentId::from("a"),
            ComponentId::from("b"),
            ComponentId::from("c"),
        ];
        let moves = distribute(&scene, &model, &ids, DistributeAxis::Horizontal).unwrap();
        assert_eq!(moves.len(), 3);
        // a stays, c stays; b lands midway
        let get = |name: &str| {
            moves
                .iter()
                .find(|(id, _)| id.as_str() == name)
                .unwrap()
                .1
                .x
        };
        let a = get("a");
        let b = get("b");
        let c = get("c");
        assert!((a - 0.0).abs() < 1e-3, "a={a}");
        assert!((c - 100.0).abs() < 1e-3, "c={c}");
        // equal centre-to-centre-ish gaps after subtracting body width
        assert!((b - a - (c - b)).abs() < 1e-2, "a={a} b={b} c={c}");
    }

    #[test]
    fn distribute_requires_three() {
        let (model, scene) = fixture(&[("a", 0.0, 0.0), ("b", 5.0, 0.0)]);
        assert!(distribute(
            &scene,
            &model,
            &[ComponentId::from("a"), ComponentId::from("b")],
            DistributeAxis::Horizontal
        )
        .is_none());
    }
}
