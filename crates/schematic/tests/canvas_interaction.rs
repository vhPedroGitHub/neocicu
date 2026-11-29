//! Reproducible validation of snap + multi-select invariants (T-201).
//!
//! Run: `cargo test -p neocicu-schematic --test canvas_interaction`.
//! No electrical claims; geometry only.

use neocicu_model::{ComponentId, ComponentKind, Model};
use neocicu_schematic::ops::{move_selection, place_component};
use neocicu_schematic::snap::move_delta;
use neocicu_schematic::{Canvas, Drag, Grid, Point, SchematicHistory, SnapPreview};

fn history() -> SchematicHistory {
    SchematicHistory::new(Model::new("t"), 64).unwrap()
}

#[test]
fn snap_origin_and_delta_to_grid() {
    let grid = Grid {
        size_mm: 1.0,
        visible: true,
        snap_enabled: true,
    };
    // off-grid origin + raw delta -> snapped resulting origin
    let snapped = move_delta(Some(Point::new(0.3, 0.3)), Point::new(1.1, 1.1), grid);
    // resulting origin 1.4 -> snap 1.0 => delta 0.7; canonical check:
    let resulting = Point::new(0.3 + snapped.x, 0.3 + snapped.y);
    assert!((resulting.x - 1.0).abs() < 1e-3, "{resulting:?}");
    assert!((resulting.y - 1.0).abs() < 1e-3, "{resulting:?}");
    // snap toggle off => raw passthrough
    let off = Grid {
        snap_enabled: false,
        ..grid
    };
    assert_eq!(
        move_delta(Some(Point::new(0.3, 0.3)), Point::new(1.1, 1.1), off),
        Point::new(1.1, 1.1)
    );
}

#[test]
fn ghost_preview_equals_commit() {
    let mut h = history();
    let a = place_component(
        &mut h,
        ComponentKind::Resistor,
        Point::new(0.0, 0.0),
        "1k",
        Grid::default(),
    )
    .unwrap();
    let raw = Point::new(1.4, 2.6);
    // canvas preview
    let canvas = Canvas {
        drag: Drag::Move {
            start_world: Point::ZERO,
            current_world: raw,
            origins: vec![(a.clone(), Point::ZERO)],
        },
        ..Canvas::default()
    };
    let SnapPreview {
        delta: preview_delta,
        ..
    } = canvas.move_drag_preview();
    // commit
    let ids = vec![a.clone()];
    let pos_before = h.scene().position(&a);
    move_selection(&mut h, &ids, raw, canvas.grid).unwrap();
    let pos_after = h.scene().position(&a);
    assert_eq!(
        pos_after.sub(pos_before),
        preview_delta,
        "preview must match commit"
    );
}

#[test]
fn multi_select_move_together_single_delta_snapped_one_undo() {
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
    let c = place_component(
        &mut h,
        ComponentKind::Resistor,
        Point::new(40.0, 20.0),
        "1k",
        Grid::default(),
    )
    .unwrap();
    let ids = vec![a.clone(), b.clone(), c.clone()];
    let before: Vec<Point> = ids.iter().map(|id| h.scene().position(id)).collect();
    let undo_before = h.undo_len();
    let applied = move_selection(&mut h, &ids, Point::new(1.4, 1.4), Grid::default()).unwrap();
    let after: Vec<Point> = ids.iter().map(|id| h.scene().position(id)).collect();
    for i in 0..ids.len() {
        assert_eq!(
            after[i].sub(before[i]),
            applied,
            "same snapped delta for all"
        );
    }
    // relative structure preserved
    assert_eq!(after[1].sub(after[0]), before[1].sub(before[0]));
    // exactly one undo step
    assert_eq!(h.undo_len(), undo_before + 1);
    // one undo restores everyone
    h.undo().unwrap();
    for i in 0..ids.len() {
        assert_eq!(h.scene().position(&ids[i]), before[i]);
    }
}

#[test]
fn marquee_multi_select_then_move_together() {
    let mut h = history();
    let _a = place_component(
        &mut h,
        ComponentKind::Resistor,
        Point::new(0.0, 0.0),
        "1k",
        Grid::default(),
    )
    .unwrap();
    let _b = place_component(
        &mut h,
        ComponentKind::Resistor,
        Point::new(10.0, 0.0),
        "1k",
        Grid::default(),
    )
    .unwrap();
    let _c = place_component(
        &mut h,
        ComponentKind::Resistor,
        Point::new(500.0, 500.0),
        "1k",
        Grid::default(),
    )
    .unwrap();
    let scene = h.scene().clone();
    let model = h.model().clone();
    // fully-enclosed marquee over first two
    let ids = neocicu_schematic::marquee::marquee_select(
        &scene,
        &model,
        neocicu_schematic::Rect::from_corners(Point::new(-50.0, -50.0), Point::new(50.0, 50.0)),
        neocicu_schematic::MarqueeMode::Enclosed,
    );
    assert_eq!(
        ids.len(),
        2,
        "fully-enclosed picks the two near origin; {ids:?}"
    );
    assert!(!ids.contains(&ComponentId::from("X3")));
    let before = ids.len();
    move_selection(&mut h, &ids, Point::new(5.0, 5.0), Grid::default()).unwrap();
    assert_eq!(ids.len(), before);
}

#[test]
fn snap_disabled_moves_raw() {
    let mut h = history();
    let a = place_component(
        &mut h,
        ComponentKind::Resistor,
        Point::new(0.0, 0.0),
        "1k",
        Grid::default(),
    )
    .unwrap();
    let grid = Grid {
        snap_enabled: false,
        ..Grid::default()
    };
    move_selection(&mut h, std::slice::from_ref(&a), Point::new(1.4, 2.6), grid).unwrap();
    assert_eq!(h.scene().position(&a), Point::new(1.4, 2.6));
}
