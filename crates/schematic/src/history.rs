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

/// One combined undo step: model + scene before/after (atomic).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneStep {
    model_before: Model,
    model_after: Model,
    scene_before: Scene,
    scene_after: Scene,
}

impl SceneStep {
    /// Whether the model actually changed in this step (NOT inferred from
    /// `History::undo_len`, which is wrong at capacity / `limit=0`).
    #[must_use]
    pub fn model_changed(&self) -> bool {
        self.model_before != self.model_after
    }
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
    /// Bound on combined undo entries; `0` disables combined undo storage
    /// (edits still applied + validated). Reconciles inner `History` limit.
    limit: usize,
}

impl SchematicHistory {
    /// New history over an already-valid `model`. Scene is seeded from model.
    /// `limit` bounds the combined undo stack; `0` disables undo storage while
    /// still applying + validating edits. Inner `History` limit is reconciled
    /// (schematic owns combined undo; inner private stack is not relied upon).
    ///
    /// # Errors
    /// Propagates [`HistoryError::InvalidModel`].
    pub fn new(model: Model, limit: usize) -> Result<Self, CanvasHistoryError> {
        let inner = History::new(model, usize::MAX)?;
        let mut scene = Scene::new();
        scene.sync_with_model(inner.model());
        Ok(Self {
            inner,
            scene,
            undo: Vec::new(),
            redo: Vec::new(),
            version: 0,
            limit,
        })
    }

    /// Configured combined undo bound.
    #[must_use]
    pub fn limit(&self) -> usize {
        self.limit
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

    // NOTE: no public `scene_mut`. Scene changes go through `execute_canvas`
    // (versioned + undoable); unversioned scene mutation is not exposed.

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
        let model_before = self.inner.model().clone();
        let scene_before = self.scene.clone();
        if !commands.is_empty() {
            self.inner.execute_batch(commands)?; // atomic; on error nothing applied
        }
        scene_edit(&mut self.scene);
        self.scene.sync_with_model(self.inner.model());
        let model_after = self.inner.model().clone();
        let scene_after = self.scene.clone();
        let model_changed = model_before != model_after;
        let scene_changed = scene_after != scene_before;
        if !model_changed && !scene_changed {
            // no-op: don't push, don't clear redo, but keep inner tidy
            self.reset_inner();
            return Ok(());
        }
        // rebuild inner `History`: schematic owns combined undo; don't rely on
        // inner capacity/limit; `model_changed` determined by Model compare.
        self.reset_inner();
        if self.limit > 0 {
            self.undo.push(SceneStep {
                model_before,
                model_after,
                scene_before,
                scene_after,
            });
            while self.undo.len() > self.limit {
                self.undo.remove(0);
            }
        }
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
        // restore model + scene atomically from snapshot; inner `History`
        // model store restored; combined stack authoritative.
        self.set_model(step.model_before.clone())?;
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
        self.set_model(step.model_after.clone())?;
        self.scene = step.scene_after.clone();
        self.scene.sync_with_model(self.inner.model());
        self.undo.push(step);
        self.version += 1;
        Ok(())
    }

    /// Restore inner model store to `model` (re-validated). Inner `History`
    /// private undo/redo are NOT used; combined schematic stack is authoritative.
    fn set_model(&mut self, model: Model) -> Result<(), CanvasHistoryError> {
        self.inner = History::new(model, usize::MAX)?;
        Ok(())
    }

    /// Rebuild inner `History` around current model to keep its private stack
    /// tidy (not relied upon). No change to `self.model`.
    fn reset_inner(&mut self) {
        let model = self.inner.model().clone();
        if let Ok(h) = History::new(model, usize::MAX) {
            self.inner = h;
        }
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

    #[test]
    fn combined_history_capacity_zero_and_one_keeps_model_scene_atomic() {
        let id = ComponentId::from("R1");
        let mut disabled = SchematicHistory::new(history().model().clone(), 0).unwrap();
        disabled
            .execute_canvas(
                vec![Command::SetValue {
                    id: id.clone(),
                    value: "2k".into(),
                }],
                |scene| scene.set_position(id.clone(), Point::new(4.0, 5.0)),
            )
            .unwrap();
        assert_eq!(disabled.model().components[0].value, "2k");
        assert_eq!(disabled.scene().position(&id), Point::new(4.0, 5.0));
        assert_eq!(disabled.undo_len(), 0);

        let mut bounded = history();
        bounded.limit = 1;
        bounded
            .execute_canvas(
                vec![Command::SetValue {
                    id: id.clone(),
                    value: "2k".into(),
                }],
                |scene| scene.set_position(id.clone(), Point::new(4.0, 5.0)),
            )
            .unwrap();
        bounded
            .execute_canvas(
                vec![Command::SetValue {
                    id: id.clone(),
                    value: "3k".into(),
                }],
                |scene| scene.set_position(id.clone(), Point::new(8.0, 9.0)),
            )
            .unwrap();
        assert_eq!(bounded.undo_len(), 1);
        bounded.undo().unwrap();
        assert_eq!(bounded.model().components[0].value, "2k");
        assert_eq!(bounded.scene().position(&id), Point::new(4.0, 5.0));
        bounded.redo().unwrap();
        assert_eq!(bounded.model().components[0].value, "3k");
        assert_eq!(bounded.scene().position(&id), Point::new(8.0, 9.0));
    }

    #[test]
    fn noop_preserves_redo_and_scene_mutation_is_not_exposed() {
        let mut h = history();
        let id = ComponentId::from("R1");
        h.execute(Command::SetValue {
            id,
            value: "2k".into(),
        })
        .unwrap();
        h.undo().unwrap();
        let redo = h.redo_len();
        h.execute_canvas(vec![], |_| {}).unwrap();
        assert_eq!(h.redo_len(), redo);
        assert!(h.redo().is_ok());
    }
}
