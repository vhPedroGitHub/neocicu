//! Headless, in-memory editing history for a [`Model`].
//!
//! GUI and MCP callers should own one `History` per document, read through
//! [`History::model`], and submit edits through [`History::execute`] or
//! [`History::execute_batch`]. Do not keep an independently mutable model:
//! replacing it behind the history would invalidate undo. A batch is one undo
//! step; validation occurs after the whole batch, allowing intermediate states.
//! GUI gestures may explicitly reuse a coalescing key for consecutive value
//! changes on the same stable component ID. Use a fresh key for each gesture.
//! MCP requests should normally omit the key; multi-edit requests use batches.
//! History is not persisted and does not include GUI or external side effects.
//!
//! [`Command`] and [`CoalesceKey`] have a stable, serde-friendly JSON shape
//! (`{"type": ..., "args": ...}`) so transport layers such as MCP can validate
//! tool arguments before they reach [`History`]. The transport itself is owned
//! by `neocicu-mcp-server`; this crate stays headless.

use serde::{Deserialize, Serialize};

use crate::{Component, ComponentId, Model, ValidationError};

/// An edit addressed by stable component identity, never by vector position.
///
/// Serialized as an adjacently tagged value to keep every variant shape
/// unambiguous across versions:
/// `{"type":"set_value","args":{"id":"R1","value":"2k"}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "args", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum Command {
    /// Insert an instance.
    Add(Box<Component>),
    /// Remove an instance.
    Remove(ComponentId),
    /// Change an instance's raw value.
    SetValue { id: ComponentId, value: String },
    /// Change its human-readable reference without changing its identity.
    SetReference { id: ComponentId, reference: String },
    /// Rename the design.
    SetName(String),
}

/// A caller-provided identifier for one continuous editing gesture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CoalesceKey(pub String);

/// Failure to construct or apply an edit.
#[derive(Debug)]
pub enum HistoryError {
    /// The target component is absent.
    MissingComponent(ComponentId),
    /// The resulting design is invalid.
    InvalidModel(ValidationError),
    /// An empty transaction has no meaning.
    EmptyBatch,
    /// No entry exists in the requested direction.
    NoUndo,
    /// No entry exists in the requested direction.
    NoRedo,
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingComponent(id) => write!(f, "component not found: {id}"),
            Self::InvalidModel(error) => write!(f, "invalid model: {error}"),
            Self::EmptyBatch => write!(f, "empty batch"),
            Self::NoUndo => write!(f, "nothing to undo"),
            Self::NoRedo => write!(f, "nothing to redo"),
        }
    }
}

impl std::error::Error for HistoryError {}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Merge {
    key: CoalesceKey,
    id: ComponentId,
}

#[derive(Debug)]
struct Entry {
    before: Model,
    after: Model,
    merge: Option<Merge>,
}

/// Owns a valid model and bounded undo/redo stacks.
///
/// Snapshots guarantee atomic rollback even when a later command fails. Memory
/// use is proportional to model size times the configured entry limit.
#[derive(Debug)]
pub struct History {
    model: Model,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    limit: usize,
}

impl History {
    /// Create a history for an already valid model. A zero limit disables
    /// undo storage while still applying and validating edits.
    ///
    /// # Errors
    /// Returns an error if the initial model fails structural validation.
    pub fn new(model: Model, limit: usize) -> Result<Self, HistoryError> {
        model.validate().map_err(HistoryError::InvalidModel)?;
        Ok(Self {
            model,
            undo: Vec::new(),
            redo: Vec::new(),
            limit,
        })
    }

    /// Current model; mutations must go through this history.
    pub fn model(&self) -> &Model {
        &self.model
    }
    /// Number of undo steps available.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }
    /// Number of redo steps available.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
    /// Configured maximum number of undo steps; zero disables storage.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Apply one command, optionally merging consecutive value changes.
    ///
    /// Only `SetValue` commands for the same ID and key can merge. Failed or
    /// no-op edits do not change the history or discard redo.
    ///
    /// # Errors
    /// Returns an error if the target is missing or the resulting model is invalid.
    pub fn execute(
        &mut self,
        command: Command,
        key: Option<CoalesceKey>,
    ) -> Result<(), HistoryError> {
        let merge = match (&command, key) {
            (Command::SetValue { id, .. }, Some(key)) => Some(Merge {
                key,
                id: id.clone(),
            }),
            _ => None,
        };
        self.apply(vec![command], merge)
    }

    /// Apply a nonempty batch atomically as a single undo step.
    ///
    /// # Errors
    /// Returns an error for an empty batch, a missing target, or an invalid final model.
    pub fn execute_batch(&mut self, commands: Vec<Command>) -> Result<(), HistoryError> {
        if commands.is_empty() {
            return Err(HistoryError::EmptyBatch);
        }
        self.apply(commands, None)
    }

    fn apply(&mut self, commands: Vec<Command>, merge: Option<Merge>) -> Result<(), HistoryError> {
        let mut next = self.model.clone();
        for command in commands {
            match command {
                Command::Add(component) => next.components.push(*component),
                Command::Remove(id) => {
                    let index = next
                        .components
                        .iter()
                        .position(|c| c.id == id)
                        .ok_or(HistoryError::MissingComponent(id))?;
                    next.components.remove(index);
                }
                Command::SetValue { id, value } => {
                    next.components
                        .iter_mut()
                        .find(|c| c.id == id)
                        .ok_or(HistoryError::MissingComponent(id))?
                        .value = value;
                }
                Command::SetReference { id, reference } => {
                    next.components
                        .iter_mut()
                        .find(|c| c.id == id)
                        .ok_or(HistoryError::MissingComponent(id))?
                        .reference = reference;
                }
                Command::SetName(name) => next.name = name,
            }
        }
        next.validate().map_err(HistoryError::InvalidModel)?;
        if next == self.model {
            return Ok(());
        }
        let can_merge = self.redo.is_empty()
            && merge.is_some()
            && self.undo.last().is_some_and(|entry| entry.merge == merge);
        self.redo.clear();
        if can_merge {
            let entry = self.undo.last_mut().expect("merge requires an entry");
            entry.after = next.clone();
            if entry.before == entry.after {
                self.undo.pop();
            }
        } else if self.limit > 0 {
            if self.undo.len() == self.limit {
                self.undo.remove(0);
            }
            self.undo.push(Entry {
                before: self.model.clone(),
                after: next.clone(),
                merge,
            });
        }
        self.model = next;
        Ok(())
    }

    /// Restore the previous state.
    ///
    /// # Errors
    /// Returns [`HistoryError::NoUndo`] when no undo step exists.
    pub fn undo(&mut self) -> Result<(), HistoryError> {
        let mut entry = self.undo.pop().ok_or(HistoryError::NoUndo)?;
        self.model = entry.before.clone();
        // Undo/redo is a gesture boundary, even when returning to the tip.
        entry.merge = None;
        self.redo.push(entry);
        Ok(())
    }

    /// Restore the most recently undone state.
    ///
    /// # Errors
    /// Returns [`HistoryError::NoRedo`] when no redo step exists.
    pub fn redo(&mut self) -> Result<(), HistoryError> {
        let entry = self.redo.pop().ok_or(HistoryError::NoRedo)?;
        self.model = entry.after.clone();
        self.undo.push(entry);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ComponentKind;

    fn history(limit: usize) -> History {
        let mut model = Model::new("original");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        History::new(model, limit).unwrap()
    }
    fn value(value: &str) -> Command {
        Command::SetValue {
            id: "R1".into(),
            value: value.into(),
        }
    }
    #[test]
    fn branching_noop_and_errors_preserve_redo() {
        let mut h = history(4);
        h.execute(value("2k"), None).unwrap();
        h.undo().unwrap();
        assert!(matches!(
            h.execute(Command::Remove("missing".into()), None),
            Err(HistoryError::MissingComponent(_))
        ));
        h.execute(value("1k"), None).unwrap();
        assert_eq!(h.redo_len(), 1);
        h.redo().unwrap();
        assert_eq!(h.model().components[0].value, "2k");
        h.undo().unwrap();
        h.execute(value("3k"), None).unwrap();
        assert!(matches!(h.redo(), Err(HistoryError::NoRedo)));
        h.undo().unwrap();
        assert_eq!(h.model().components[0].value, "1k");
    }
    #[test]
    fn batch_is_atomic_and_validates_final_state() {
        let mut h = history(4);
        let before = h.model().clone();
        assert!(h
            .execute_batch(vec![value("2k"), Command::Remove("missing".into())])
            .is_err());
        assert_eq!(h.model(), &before);
        assert_eq!(h.undo_len(), 0);
        assert!(matches!(
            h.execute_batch(vec![]),
            Err(HistoryError::EmptyBatch)
        ));
        h.execute_batch(vec![
            Command::SetReference {
                id: "R1".into(),
                reference: "".into(),
            },
            Command::SetReference {
                id: "R1".into(),
                reference: "R2".into(),
            },
            value("3k"),
        ])
        .unwrap();
        assert_eq!(h.model().components[0].id, ComponentId::from("R1"));
        h.undo().unwrap();
        assert_eq!(h.model(), &before);
        h.redo().unwrap();
        assert_eq!(h.model().components[0].reference, "R2");
    }
    #[test]
    fn invalid_final_model_preserves_everything() {
        let mut h = history(4);
        h.execute(value("2k"), None).unwrap();
        h.undo().unwrap();
        let before = h.model().clone();
        assert!(matches!(
            h.execute(Command::Add(Box::new(before.components[0].clone())), None),
            Err(HistoryError::InvalidModel(_))
        ));
        assert_eq!(h.model(), &before);
        assert_eq!(h.redo_len(), 1);
    }
    #[test]
    fn coalescing_and_boundaries() {
        let mut h = history(4);
        let key = Some(CoalesceKey("drag-1".into()));
        h.execute(value("2k"), key.clone()).unwrap();
        h.execute(value("3k"), key.clone()).unwrap();
        assert_eq!(h.undo_len(), 1);
        h.undo().unwrap();
        assert_eq!(h.model().components[0].value, "1k");
        h.redo().unwrap();
        h.execute(value("4k"), key).unwrap();
        assert_eq!(h.undo_len(), 2);
        h.undo().unwrap();
        assert_eq!(h.model().components[0].value, "3k");
    }
    #[test]
    fn limits_and_missing_history() {
        let mut h = history(1);
        assert_eq!(h.limit(), 1);
        h.execute(value("2k"), None).unwrap();
        h.execute(value("3k"), None).unwrap();
        h.undo().unwrap();
        assert_eq!(h.model().components[0].value, "2k");
        assert!(matches!(h.undo(), Err(HistoryError::NoUndo)));
        let mut h = history(0);
        h.execute(value("2k"), None).unwrap();
        assert_eq!(h.model().components[0].value, "2k");
        assert!(matches!(h.undo(), Err(HistoryError::NoUndo)));
    }
}
