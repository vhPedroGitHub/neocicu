//! Combined undo/redo for canvas operations.
//!
//! Reuses [`neocicu_model::history::History`] for *model* edits (its
//! `Command::Add`/`Remove`/`SetValue`/`SetReference`/`SetName`, atomic
//! batches, validation) and adds **scene** snapshots so canvas operations
//! (move, align, distribute, paste placement…) are one undo step per gesture,
//! never per frame. A scene-only op does not push a model step; ordering stays
//! aligned because we observe [`History::undo_len`] before/after.
//!
//! Nothing here mutates `neocicu-model` types; `Command`s are applied by the
//! inner `History`.

use neocicu_model::history::{Command, History, HistoryError};
use neocicu_model::Model;
use serde::{Deserialize, Serialize};

use crate::scene::Scene;

/// One combined undo step.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneStep {
    scene_before: Scene,
    scene_after: Scene,
    /// Whether a model edit was pushed on the inner history for this step.
    model_changed: bool,
}

/// Undo/redo error for canvas operations.
#[derive(Debug)]
pub enum CanvasHistoryError {
    /// Underlying model-history failure (invalid model, missing id, empty batch…).
    Model(HistoryError),
    /// Nothing to undo.
    NoUndo,
    /// Nothing to redo.
    NoRedo,
}

impl std::fmt::Display for CanvasHistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Model(e) => write!(f, "{e}"),
            Self::NoUndo => write!(f, "nothing to undo"),
            Self::NoRedo => write!(f, "nothing to redo"),
        }
    }
}

impl std::error::Error for CanvasHistoryError {}

impl From<HistoryError> for CanvasHistoryError {
    fn from(value: HistoryError) -> Self {
        Self::Model(value)
    }
}

/// Canvas history: existing model `History` + schematic scene snapshots.
///
/// Model reads go through [`SchematicHistory::model`]; edits go through
/// [`SchematicHistory::execute_canvas`] (or [`SchematicHistory::execute`] /
/// [`SchematicHistory::execute_batch`] for model-only edits).
#[derive(Debug)]
pub struct SchematicHistory {
    inner: History,
    scene: Scene,
    undo: Vec<SceneStep>,
    redo: Vec<SceneStep>,
    /// Monotonic version bumped on every scene/model change; cache key for
    /// rebuilding derived structures (e.g. spatial index) only on change.
    version: u64,
}

impl SchematicHistory {
    /// New history over an already-valid `model`. Scene is seeded from model.
    ///
    /// # Errors
    /// Propagates [`HistoryError::InvalidModel`].
    pub fn new(model: Model, limit: usize) -> Result<Self, CanvasHistoryError> {
        let inner = History::new(model, limit)?;
        let mut scene = Scene::new();
        scene.sync_with_model(inner.model());
        Ok(Self {
            inner,
            scene,
            undo: Vec::new(),
            redo: Vec::new(),
            version: 0,
        })
    }

    /// Underlying model-history (existing `History`).
    #[must_use]
    pub fn history(&self) -> &History {
        &self.inner
    }

    /// Current model.
    #[must_use]
    pub fn model(&self) -> &Model {
        self.inner.model()
    }

    /// Current scene.
    #[must_use]
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Mutable scene access *without* undo tracking (e.g. transient preview
    /// state). Prefer [`SchematicHistory::execute_canvas`] for real edits.
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Monotonic change version (scene + model + undo/redo).
    #[must_use]
    pub fn scene_version(&self) -> u64 {
        self.version
    }

    /// The single canvas editing entry point.
    ///
    /// `commands` are applied to the model atomically (may be empty);
    /// `scene_edit` mutates the scene; scene is then synced with the model.
    /// One combined undo step is pushed if anything changed. On model error
    /// nothing changes (atomic rollback by inner `History`; scene untouched).
    ///
    /// # Errors
    /// [`CanvasHistoryError::Model`] on validation/missing-target failure.
    pub fn execute_canvas(
        &mut self,
        commands: Vec<Command>,
        scene_edit: impl FnOnce(&mut Scene),
    ) -> Result<(), CanvasHistoryError> {
        let scene_before = self.scene.clone();
        let model_undo_before = self.inner.undo_len();
        if !commands.is_empty() {
            self.inner.execute_batch(commands)?; // atomic; on error nothing applied
        }
        scene_edit(&mut self.scene);
        self.scene.sync_with_model(self.inner.model());
        let scene_after = self.scene.clone();
        let model_changed = self.inner.undo_len() > model_undo_before;
        if scene_after == scene_before && !model_changed {
            return Ok(()); // no-op; don't push, don't clear redo
        }
        self.undo.push(SceneStep {
            scene_before,
            scene_after,
            model_changed,
        });
        self.redo.clear();
        self.version += 1;
        Ok(())
    }

    /// Model-only edit through inner history as one combined step.
    ///
    /// # Errors
    /// [`CanvasHistoryError::Model`].
    pub fn execute(&mut self, command: Command) -> Result<(), CanvasHistoryError> {
        self.execute_canvas(vec![command], |_| {})
    }

    /// Atomic model-only batch as one combined step.
    ///
    /// # Errors
    /// [`CanvasHistoryError::Model`]; empty batch rejected by inner history.
    pub fn execute_batch(&mut self, commands: Vec<Command>) -> Result<(), CanvasHistoryError> {
        self.execute_canvas(commands, |_| {})
    }

    /// Undo one combined step: restore scene; undo inner model edit if any.
    ///
    /// # Errors
    /// [`CanvasHistoryError::NoUndo`].
    pub fn undo(&mut self) -> Result<(), CanvasHistoryError> {
        let step = self.undo.pop().ok_or(CanvasHistoryError::NoUndo)?;
        if step.model_changed {
            self.inner.undo()?;
        }
        self.scene = step.scene_before.clone();
        self.scene.sync_with_model(self.inner.model());
        self.redo.push(step);
        self.version += 1;
        Ok(())
    }

    /// Redo one combined step.
    ///
    /// # Errors
    /// [`CanvasHistoryError::NoRedo`].
    pub fn redo(&mut self) -> Result<(), CanvasHistoryError> {
        let step = self.redo.pop().ok_or(CanvasHistoryError::NoRedo)?;
        if step.model_changed {
            self.inner.redo()?;
        }
        self.scene = step.scene_after.clone();
        self.scene.sync_with_model(self.inner.model());
        self.undo.push(step);
        self.version += 1;
        Ok(())
    }
}

/// Convenience re-exports.
pub use neocicu_model::history::CoalesceKey;

/// `Serde`-friendly snapshot (scene only; model handled by app/persistence).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CanvasSnapshot {
    pub scene: Scene,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;
    use neocicu_model::{ComponentId, ComponentKind};

    fn history() -> SchematicHistory {
        let mut m = Model::new("t");
        m.add_component("R1", ComponentKind::Resistor, "1k");
        SchematicHistory::new(m, 16).unwrap()
    }

    #[test]
    fn scene_only_move_is_one_undo_step() {
        let mut h = history();
        let id = ComponentId::from("R1");
        h.execute_canvas(vec![], |scene| {
            scene.set_position(id.clone(), Point::new(5.0, 5.0))
        })
        .unwrap();
        assert_eq!(h.undo_len(), 1);
        assert_eq!(h.scene().position(&id), Point::new(5.0, 5.0));
        // not a model change
        assert_eq!(h.model().components[0].value, "1k");
        h.undo().unwrap();
        assert_eq!(h.scene().position(&id), Point::ZERO);
        assert_eq!(h.undo_len(), 0);
        h.redo().unwrap();
        assert_eq!(h.scene().position(&id), Point::new(5.0, 5.0));
    }

    #[test]
    fn model_and_scene_are_atomic_and_undo_together() {
        let mut h = history();
        let id = ComponentId::from("R1");
        h.execute_canvas(
            vec![Command::SetValue {
                id: id.clone(),
                value: "2k".into(),
            }],
            |scene| scene.set_position(id.clone(), Point::new(9.0, 9.0)),
        )
        .unwrap();
        assert_eq!(h.model().components[0].value, "2k");
        h.undo().unwrap();
        assert_eq!(h.model().components[0].value, "1k");
        assert_eq!(h.scene().position(&id), Point::ZERO);
        h.redo().unwrap();
        assert_eq!(h.model().components[0].value, "2k");
        assert_eq!(h.scene().position(&id), Point::new(9.0, 9.0));
    }

    #[test]
    fn failed_model_edit_rolls_back_scene() {
        let mut h = history();
        let before = h.scene().clone();
        let res = h.execute_canvas(vec![Command::Remove("missing".into())], |scene| {
            scene.set_position(ComponentId::from("R1"), Point::new(99.0, 99.0));
        });
        assert!(res.is_err());
        assert_eq!(h.scene(), &before);
        assert_eq!(h.undo_len(), 0);
    }

    #[test]
    fn add_and_remove_sync_scene() {
        let mut h = history();
        let added =
            neocicu_model::Component::new("C1", ComponentKind::Capacitor, "1n").with_id("C1");
        h.execute_canvas(vec![Command::Add(Box::new(added))], |scene| {
            scene.set_position(ComponentId::from("C1"), Point::new(3.0, 4.0));
        })
        .unwrap();
        assert_eq!(
            h.scene().position(&ComponentId::from("C1")),
            Point::new(3.0, 4.0)
        );
        h.execute_batch(vec![Command::Remove(ComponentId::from("C1"))])
            .unwrap();
        assert!(!h.scene().placements.contains_key(&ComponentId::from("C1")));
        h.undo().unwrap();
        assert_eq!(
            h.scene().position(&ComponentId::from("C1")),
            Point::new(3.0, 4.0)
        );
    }

    #[test]
    fn noop_does_not_push() {
        let mut h = history();
        h.execute_canvas(vec![], |_| {}).unwrap();
        assert_eq!(h.undo_len(), 0);
    }
}
