//! Schematic capture layer over [`neocicu_model::Model`].
//!
//! `Schematic` wraps a model; the headless canvas layer adds **placement
//! scene**, **camera**, **snap/grid**, **selection**, **hit-testing**,
//! **marquee**, **rubber-band move**, **copy/cut/paste/duplicate with stable
//! id remap**, **align/distribute**, and **combined undo/redo**
//! ([`SchematicHistory`] wrapping [`neocicu_model::history::History`]).
//!
//! # Scope (T-201)
//!
//! Interaction only. **No wiring/nets/junctions/net extraction (T-203)**, no
//! ERC, no symbol library, no hierarchy, no electrical changes. World units
//! are millimetres. Nothing here mutates `neocicu-model` semantics.

pub mod align;
pub mod annotation;
pub mod canvas;
pub mod clipboard;
pub mod erc;
pub mod export;
pub mod geom;
pub mod hierarchy;
pub mod history;
pub mod hit;
pub mod ids;
pub mod layout;
pub mod marquee;
pub mod ops;
pub mod scene;
pub mod selection;
pub mod snap;
pub mod spatial;
pub mod symbol;
pub mod view;
pub mod wiring;

use neocicu_model::Model;

pub use align::{AlignEdge, DistributeAxis};
pub use annotation::{
    annotate_missing, bill_of_materials, AnnotationError, BillOfMaterials, BomRow,
};
pub use canvas::{Canvas, CanvasPerfCounters, Drag, SnapPreview, Tool};
pub use clipboard::Clipboard;
pub use erc::{ErcError, ErcIssue, ErcReport, Severity as ErcSeverity};
pub use export::{
    as_model_sheet, export_spice, export_svg, SpiceBinding, SpiceExportError, SpicePrimitive,
    SvgExportError,
};
pub use geom::{Point, Rect, Size};
pub use hierarchy::{DocumentError, SchematicDocument};
pub use history::{CanvasHistoryError, SchematicHistory};
pub use hit::Hit;
pub use marquee::MarqueeMode;
pub use scene::{Placement, Scene};
pub use selection::Selection;
pub use snap::Grid;
pub use spatial::SpatialIndex;
pub use symbol::{SymbolDefinition, SymbolError, SymbolLibrary, SymbolPin, SymbolVariant};
pub use view::Camera;
pub use wiring::{BusEntry, BusPath, NetLabel, WireNode, WirePath, WiringError, WiringGraph};

/// A schematic sheet view of a [`Model`].
#[derive(Debug, Clone)]
pub struct Schematic {
    pub model: Model,
}

impl Schematic {
    pub fn from_model(model: &Model) -> Self {
        Self {
            model: model.clone(),
        }
    }

    pub fn component_count(&self) -> usize {
        self.model.component_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    #[test]
    fn wraps_model() {
        let mut m = Model::new("x");
        m.add_component("U1", ComponentKind::Microcontroller, "STM32F103");
        let s = Schematic::from_model(&m);
        assert_eq!(s.component_count(), 1);
    }
}
