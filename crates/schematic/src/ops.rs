//! High-level canvas operations on [`SchematicHistory`]. Each op is one
//! combined undo step. Pure construction + application; no electrical changes.

use neocicu_model::history::Command;
use neocicu_model::{Component, ComponentId, ComponentKind, Model};

use crate::align::{align, distribute, AlignEdge, DistributeAxis, MIN_ALIGN, MIN_DISTRIBUTE};
use crate::clipboard::{Clipboard, PastePlan, DEFAULT_PASTE_OFFSET_MM};
use crate::geom::Point;
use crate::history::{CanvasHistoryError, SchematicHistory};
use crate::ids::{next_reference_for, unique_component_id};
use crate::layout::default_pins;
use crate::snap::Grid;
use crate::symbol::SymbolDefinition;
use crate::wiring::{NetLabel, WireNode, WirePath};

/// Reference-letter prefix per kind for freshly placed components.
#[must_use]
pub fn reference_letter(kind: ComponentKind) -> &'static str {
    match kind {
        ComponentKind::Resistor => "R",
        ComponentKind::Capacitor => "C",
        ComponentKind::Inductor => "L",
        ComponentKind::VoltageSource => "V",
        ComponentKind::CurrentSource => "I",
        ComponentKind::Diode => "D",
        ComponentKind::BjtNpn | ComponentKind::BjtPnp => "Q",
        ComponentKind::MosfetN | ComponentKind::MosfetP => "M",
        ComponentKind::OpAmp => "U",
        ComponentKind::Microcontroller => "U",
        ComponentKind::LogicGate => "U",
        ComponentKind::Connector => "J",
        _ => "X",
    }
}

/// Place a new component of `kind` at `at` (snapped to grid). Creates a stable
/// unique id + unique reference + default placeholder pins; no connectivity.
/// Returns the new component id.
///
/// # Errors
/// [`CanvasHistoryError`] on invalid model result.
pub fn place_component(
    history: &mut SchematicHistory,
    kind: ComponentKind,
    at: Point,
    value: &str,
    grid: Grid,
) -> Result<ComponentId, CanvasHistoryError> {
    let model = history.model().clone();
    let letter = reference_letter(kind);
    let reference = next_reference_for(
        &model
            .components
            .iter()
            .map(|c| c.reference.clone())
            .collect(),
        letter,
    );
    let id = unique_component_id(&model, &reference);
    let component = Component::new(reference, kind, value)
        .with_id(id.clone())
        .with_pins(default_pins(kind));
    let position = grid.snap_point(at);
    history.execute_canvas(vec![Command::Add(Box::new(component))], |scene| {
        scene.set_position(id.clone(), position);
    })?;
    Ok(id)
}

/// Place a component from a library definition, preserving the symbol's stable
/// pin identifiers and external symbol reference in the model.
pub fn place_symbol(
    history: &mut SchematicHistory,
    symbol: &SymbolDefinition,
    at: Point,
    value: &str,
    grid: Grid,
) -> Result<ComponentId, CanvasHistoryError> {
    symbol.validate().map_err(|error| {
        CanvasHistoryError::Model(neocicu_model::history::HistoryError::InvalidModel(
            neocicu_model::ValidationError::InvalidField {
                field: "symbol".into(),
                reason: format!("invalid symbol definition: {error:?}"),
            },
        ))
    })?;
    let model = history.model().clone();
    let reference = next_reference_for(
        &model
            .components
            .iter()
            .map(|c| c.reference.clone())
            .collect(),
        reference_letter(symbol.kind),
    );
    let id = unique_component_id(&model, &reference);
    let component = Component::new(reference, symbol.kind, value)
        .with_id(id.clone())
        .with_pins(symbol.pins.iter().map(|pin| pin.pin.clone()).collect())
        .with_symbol(neocicu_model::SymbolRef::new(&symbol.id));
    let position = grid.snap_point(at);
    history.execute_canvas(vec![Command::Add(Box::new(component))], |scene| {
        scene.set_position(id.clone(), position);
        scene.set_symbol(id.clone(), symbol.clone());
    })?;
    Ok(id)
}

/// Replace the geometry snapshot on every placed instance referencing `symbol`.
pub fn update_symbol_instances(
    history: &mut SchematicHistory,
    symbol: &SymbolDefinition,
) -> Result<usize, CanvasHistoryError> {
    symbol.validate().map_err(|error| {
        CanvasHistoryError::Model(neocicu_model::history::HistoryError::InvalidModel(
            neocicu_model::ValidationError::InvalidField {
                field: "symbol".into(),
                reason: format!("invalid symbol definition: {error:?}"),
            },
        ))
    })?;
    let ids: Vec<_> = history
        .model()
        .components
        .iter()
        .filter(|component| {
            component
                .symbol
                .as_ref()
                .is_some_and(|reference| reference.name == symbol.id)
        })
        .map(|component| component.id.clone())
        .collect();
    let count = ids.len();
    if count > 0 {
        history.execute_canvas(vec![], |scene| {
            for id in &ids {
                scene.set_symbol(id.clone(), symbol.clone());
            }
        })?;
    }
    Ok(count)
}

/// Add one validated electrical path as a single undoable scene operation.
pub fn add_wire(history: &mut SchematicHistory, wire: WirePath) -> Result<(), String> {
    let mut wiring = history.scene().wiring.clone();
    wiring
        .add_wire(wire)
        .map_err(|error| format!("{error:?}"))?;
    history
        .execute_canvas(vec![], |scene| scene.wiring = wiring)
        .map_err(|error| error.to_string())
}

pub fn add_net_label(history: &mut SchematicHistory, label: NetLabel) -> Result<(), String> {
    let mut wiring = history.scene().wiring.clone();
    wiring
        .add_label(label)
        .map_err(|error| format!("{error:?}"))?;
    history
        .execute_canvas(vec![], |scene| scene.wiring = wiring)
        .map_err(|error| error.to_string())
}

pub fn mark_no_connect(
    history: &mut SchematicHistory,
    component: ComponentId,
    pin: neocicu_model::PinId,
) -> Result<(), String> {
    let mut wiring = history.scene().wiring.clone();
    wiring
        .mark_no_connect(component, pin)
        .map_err(|error| format!("{error:?}"))?;
    history
        .execute_canvas(vec![], |scene| scene.wiring = wiring)
        .map_err(|error| error.to_string())
}

pub fn annotate_missing_references(history: &mut SchematicHistory) -> Result<usize, String> {
    let mut updated = history.model().clone();
    crate::annotation::annotate_missing(&mut updated).map_err(|error| format!("{error:?}"))?;
    let commands = history
        .model()
        .components
        .iter()
        .zip(&updated.components)
        .filter(|(before, after)| before.reference != after.reference)
        .map(|(before, after)| Command::SetReference {
            id: before.id.clone(),
            reference: after.reference.clone(),
        })
        .collect::<Vec<_>>();
    let count = commands.len();
    if count > 0 {
        history
            .execute_canvas(commands, |_| {})
            .map_err(|error| error.to_string())?;
    }
    Ok(count)
}

/// Build a deterministic orthogonal route between two component pins.
pub fn route_between_pins(
    id: impl Into<String>,
    start: (ComponentId, neocicu_model::PinId, Point),
    end: (ComponentId, neocicu_model::PinId, Point),
) -> WirePath {
    let (start_component, start_pin, a) = start;
    let (end_component, end_pin, b) = end;
    let mut vertices = vec![a];
    if a.x != b.x && a.y != b.y {
        vertices.push(Point::new(b.x, a.y));
    }
    vertices.push(b);
    WirePath {
        id: id.into(),
        start: WireNode::Pin {
            component: start_component,
            pin: start_pin,
        },
        end: WireNode::Pin {
            component: end_component,
            pin: end_pin,
        },
        vertices,
    }
}

/// Delete selected components. Empty selection is a no-op error-free.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn delete_selection(
    history: &mut SchematicHistory,
    ids: &[ComponentId],
) -> Result<usize, CanvasHistoryError> {
    let commands: Vec<Command> = ids
        .iter()
        .filter(|id| history.model().components.iter().any(|c| &c.id == *id))
        .map(|id| Command::Remove(id.clone()))
        .collect();
    let n = commands.len();
    if commands.is_empty() {
        return Ok(0);
    }
    history.execute_canvas(commands, |scene| {
        for id in ids {
            scene.remove(id);
        }
    })?;
    Ok(n)
}

/// Move `ids` by `delta` (world mm), snapped to grid on the resulting origin.
/// One undo step. No model change. Returns applied snapped delta.
///
/// # Errors
/// [`CanvasHistoryError`] (scene-only ops don't fail, but signature stays uniform).
pub fn move_selection(
    history: &mut SchematicHistory,
    ids: &[ComponentId],
    delta: Point,
    grid: Grid,
) -> Result<Point, CanvasHistoryError> {
    // snap resulting origins to grid: compute snapped delta from first origin
    let snapped_delta = snap_move_delta(history, ids, delta, grid);
    if snapped_delta == Point::ZERO || ids.is_empty() {
        return Ok(snapped_delta);
    }
    history.execute_canvas(vec![], |scene| scene.translate(ids, snapped_delta))?;
    Ok(snapped_delta)
}

/// Compute the grid-snapped delta for moving `ids` by raw `delta`.
#[must_use]
pub fn snap_move_delta(
    history: &SchematicHistory,
    ids: &[ComponentId],
    delta: Point,
    grid: Grid,
) -> Point {
    if !grid.snap_enabled {
        return delta;
    }
    // Snap the *moved origin* of the first known id, derive effective delta.
    let scene = history.scene();
    if let Some(first) = ids.first() {
        let origin = scene.position(first);
        let snapped_target = grid.snap_point(origin.add(delta));
        snapped_target.sub(origin)
    } else {
        grid.snap_delta(delta)
    }
}

/// Nudge `ids` by `delta` already in world mm (arrow keys). Snaps resulting
/// origin when snapping enabled. One undo step.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn nudge_selection(
    history: &mut SchematicHistory,
    ids: &[ComponentId],
    delta: Point,
    grid: Grid,
) -> Result<Point, CanvasHistoryError> {
    move_selection(history, ids, delta, grid)
}

/// Apply align moves. `None`-safe: returns `Ok(false)` if <2.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn apply_align(
    history: &mut SchematicHistory,
    ids: &[ComponentId],
    edge: AlignEdge,
) -> Result<bool, CanvasHistoryError> {
    let model = history.model().clone();
    let scene = history.scene().clone();
    let Some(moves) = align(&scene, &model, ids, edge) else {
        return Ok(false);
    };
    apply_moves(history, moves)?;
    Ok(true)
}

/// Apply distribute moves. `Ok(false)` if <3.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn apply_distribute(
    history: &mut SchematicHistory,
    ids: &[ComponentId],
    axis: DistributeAxis,
) -> Result<bool, CanvasHistoryError> {
    let model = history.model().clone();
    let scene = history.scene().clone();
    let Some(moves) = distribute(&scene, &model, ids, axis) else {
        return Ok(false);
    };
    apply_moves(history, moves)?;
    Ok(true)
}

/// Apply a set of `(id, new_origin)` moves as one scene-only undo step.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn apply_moves(
    history: &mut SchematicHistory,
    moves: Vec<(ComponentId, Point)>,
) -> Result<(), CanvasHistoryError> {
    history.execute_canvas(vec![], |scene| {
        for (id, origin) in moves {
            scene.set_position(id, origin);
        }
    })
}

/// Capture selection to a clipboard snapshot. `None` if empty.
#[must_use]
pub fn copy_selection(history: &SchematicHistory, ids: &[ComponentId]) -> Option<Clipboard> {
    Clipboard::capture(history.model(), history.scene(), ids)
}

/// Cut = copy + delete (one undo step covers delete; clipboard snapshot
/// retained). Returns clipboard snapshot.
///
/// # Errors
/// [`CanvasHistoryError`] from delete.
pub fn cut_selection(
    history: &mut SchematicHistory,
    ids: &[ComponentId],
) -> Result<Option<Clipboard>, CanvasHistoryError> {
    let clip = copy_selection(history, ids);
    if clip.is_some() {
        delete_selection(history, ids)?;
    }
    Ok(clip)
}

/// Build a paste plan.
#[must_use]
pub fn paste_plan(
    clip: &Clipboard,
    history: &SchematicHistory,
    insert_at: Point,
    grid: Grid,
) -> PastePlan {
    clip.paste_plan(history.model(), insert_at, Point::ZERO, grid)
}

/// Paste at `insert_at` with an extra `offset`. One atomic undo step. Returns
/// new ids.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn paste(
    history: &mut SchematicHistory,
    clip: &Clipboard,
    insert_at: Point,
    offset: Point,
    grid: Grid,
) -> Result<Vec<ComponentId>, CanvasHistoryError> {
    if clip.is_empty() {
        return Ok(Vec::new());
    }
    let plan = clip.paste_plan(history.model(), insert_at, offset, grid);
    let new_ids = plan.new_ids.clone();
    let inserts = plan.scene_inserts.clone();
    let symbol_inserts = plan.symbol_inserts.clone();
    history.execute_canvas(plan.commands, |scene| {
        for (id, placement) in inserts {
            scene.insert(id, placement);
        }
        for (id, symbol) in symbol_inserts {
            scene.set_symbol(id, symbol);
        }
    })?;
    Ok(new_ids)
}

/// Paste with default offset (duplicate-style) at `insert_at`.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn paste_offset(
    history: &mut SchematicHistory,
    clip: &Clipboard,
    insert_at: Point,
    grid: Grid,
) -> Result<Vec<ComponentId>, CanvasHistoryError> {
    paste(
        history,
        clip,
        insert_at,
        Point::new(DEFAULT_PASTE_OFFSET_MM, DEFAULT_PASTE_OFFSET_MM),
        grid,
    )
}

/// Duplicate `ids` in place + offset; stable id remap; one undo step. Returns
/// new ids. Empty if nothing to duplicate.
///
/// # Errors
/// [`CanvasHistoryError`].
pub fn duplicate(
    history: &mut SchematicHistory,
    ids: &[ComponentId],
    offset: Point,
    grid: Grid,
) -> Result<Vec<ComponentId>, CanvasHistoryError> {
    let Some(clip) = copy_selection(history, ids) else {
        return Ok(Vec::new());
    };
    // duplicate anchor = clipboard anchor; insert at anchor + offset
    let insert_at = clip.anchor;
    paste(history, &clip, insert_at, offset, grid)
}

/// `true` if align is available for `n` selected.
#[must_use]
pub fn can_align(n: usize) -> bool {
    n >= MIN_ALIGN
}

/// `true` if distribute is available for `n` selected.
#[must_use]
pub fn can_distribute(n: usize) -> bool {
    n >= MIN_DISTRIBUTE
}

/// Model helper: is `id` present?
#[must_use]
pub fn has_component(model: &Model, id: &ComponentId) -> bool {
    model.components.iter().any(|c| &c.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    fn history() -> SchematicHistory {
        SchematicHistory::new(Model::new("t"), 32).unwrap()
    }

    #[test]
    fn place_creates_unique_stable_component() {
        let mut h = history();
        let a = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(0.4, 0.4),
            "1k",
            Grid::default(),
        )
        .unwrap();
        let b = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(5.0, 0.0),
            "1k",
            Grid::default(),
        )
        .unwrap();
        assert_ne!(a, b);
        assert_eq!(h.model().component_count(), 2);
        let refs: Vec<&str> = h
            .model()
            .components
            .iter()
            .map(|c| c.reference.as_str())
            .collect();
        assert!(refs.contains(&"R1") && refs.contains(&"R2"), "{refs:?}");
        // snapped placement
        assert_eq!(h.scene().position(&a), Point::new(0.0, 0.0));
        assert!(h.model().validate().is_ok());
    }

    #[test]
    fn move_snaps_and_is_one_step() {
        let mut h = history();
        let id = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(0.0, 0.0),
            "1k",
            Grid::default(),
        )
        .unwrap();
        let before = h.undo_len();
        let applied = move_selection(
            &mut h,
            std::slice::from_ref(&id),
            Point::new(1.4, 1.4),
            Grid::default(),
        )
        .unwrap();
        assert_eq!(applied, Point::new(1.0, 1.0));
        assert_eq!(h.scene().position(&id), Point::new(1.0, 1.0));
        assert_eq!(h.undo_len(), before + 1);
        h.undo().unwrap();
        assert_eq!(h.scene().position(&id), Point::new(0.0, 0.0));
    }

    #[test]
    fn delete_is_one_step_and_undoable() {
        let mut h = history();
        let id = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::ZERO,
            "1k",
            Grid::default(),
        )
        .unwrap();
        let n = delete_selection(&mut h, std::slice::from_ref(&id)).unwrap();
        assert_eq!(n, 1);
        assert_eq!(h.model().component_count(), 0);
        h.undo().unwrap();
        assert_eq!(h.model().component_count(), 1);
        assert!(h.scene().placements.contains_key(&id));
    }

    #[test]
    fn copy_paste_duplicate_remap() {
        let mut h = history();
        let id = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(0.0, 0.0),
            "1k",
            Grid::default(),
        )
        .unwrap();
        let clip = copy_selection(&h, std::slice::from_ref(&id)).unwrap();
        let pasted = paste_offset(&mut h, &clip, Point::new(0.0, 0.0), Grid::default()).unwrap();
        assert_eq!(pasted.len(), 1);
        assert_ne!(pasted[0], id);
        assert_eq!(h.model().component_count(), 2);
        assert!(h.model().validate().is_ok());
        // references unique
        let refs: Vec<&str> = h
            .model()
            .components
            .iter()
            .map(|c| c.reference.as_str())
            .collect();
        assert_eq!(
            refs.iter().collect::<std::collections::BTreeSet<_>>().len(),
            2
        );
    }

    #[test]
    fn duplicate_offsets() {
        let mut h = history();
        let id = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(10.0, 10.0),
            "1k",
            Grid::default(),
        )
        .unwrap();
        let new = duplicate(
            &mut h,
            std::slice::from_ref(&id),
            Point::new(DEFAULT_PASTE_OFFSET_MM, 0.0),
            Grid::default(),
        )
        .unwrap();
        assert_eq!(new.len(), 1);
        let orig = h.scene().position(&id);
        let dup = h.scene().position(&new[0]);
        assert!((dup.x - orig.x - DEFAULT_PASTE_OFFSET_MM).abs() < 1e-3);
    }

    #[test]
    fn multi_select_move_together_single_delta() {
        let mut h = history();
        let a = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(0.0, 0.0),
            "1k",
            Grid::default(),
        )
        .unwrap();
        let b = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::new(20.0, 10.0),
            "1k",
            Grid::default(),
        )
        .unwrap();
        let ids = vec![a.clone(), b.clone()];
        let a0 = h.scene().position(&a);
        let b0 = h.scene().position(&b);
        let applied = move_selection(&mut h, &ids, Point::new(1.4, 1.4), Grid::default()).unwrap();
        let a1 = h.scene().position(&a);
        let b1 = h.scene().position(&b);
        // same snapped delta for all
        assert_eq!(a1.sub(a0), applied);
        assert_eq!(b1.sub(b0), applied);
        // relative offset preserved
        assert_eq!(b1.sub(a1), b0.sub(a0));
    }

    #[test]
    fn scene_version_bumps_on_change() {
        let mut h = history();
        let v0 = h.scene_version();
        let id = place_component(
            &mut h,
            ComponentKind::Resistor,
            Point::ZERO,
            "1k",
            Grid::default(),
        )
        .unwrap();
        assert!(h.scene_version() > v0);
        let v1 = h.scene_version();
        move_selection(
            &mut h,
            std::slice::from_ref(&id),
            Point::new(5.0, 0.0),
            Grid::default(),
        )
        .unwrap();
        assert!(h.scene_version() > v1);
    }

    #[test]
    fn align_distribute_single_step() {
        let mut h = history();
        let a = place_component(
            &mut h,
            ComponentKind::Other,
            Point::new(0.0, 0.0),
            "",
            Grid::default(),
        )
        .unwrap();
        let b = place_component(
            &mut h,
            ComponentKind::Other,
            Point::new(30.0, 5.0),
            "",
            Grid::default(),
        )
        .unwrap();
        let c = place_component(
            &mut h,
            ComponentKind::Other,
            Point::new(100.0, 9.0),
            "",
            Grid::default(),
        )
        .unwrap();
        let ids = vec![a, b, c];
        let before = h.undo_len();
        assert!(apply_align(&mut h, &ids, AlignEdge::Top).unwrap());
        assert_eq!(h.undo_len(), before + 1);
        assert!(apply_distribute(&mut h, &ids, DistributeAxis::Horizontal).unwrap());
        assert!(can_align(2) && can_distribute(3) && !can_distribute(2));
    }
}
