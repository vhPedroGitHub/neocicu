//! MCP `tools/call` handlers for editing history.
//!
//! The handlers are deliberately transport-independent: T-401 can register the
//! definitions from [`tool_definitions`] and forward `arguments` to
//! [`HistorySession::call`]. Every successful result reports the resulting
//! model, stack depths and the configured limit. The structural validation is
//! performed by [`neocicu_model::history::History`] on the final state of each
//! edit; no simulation or persistence is implied.

use neocicu_model::history::{CoalesceKey, Command, History, HistoryError};
use neocicu_model::Model;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One command edit. `coalesce_key` groups consecutive value changes of the
/// same component into a single undo step.
pub const EDIT: &str = "edit";
/// A nonempty, atomic transaction: one undo step and one final validation.
pub const BATCH_EDIT: &str = "batch_edit";
/// Restore the state before the last undoable edit.
pub const UNDO: &str = "undo";
/// Restore the most recently undone state.
pub const REDO: &str = "redo";
/// Read the current model and history depths without changing either.
pub const HISTORY_STATE: &str = "history_state";

/// A tool description ready to be registered by the MCP server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
}

/// Tool definitions for the history surface, in registration order.
pub fn tool_definitions() -> Vec<ToolDefinition> {
    let command = json!({
        "type": "object",
        "properties": {
            "type": { "enum": ["add", "remove", "set_value", "set_reference", "set_name"] },
            "args": {}
        },
        "required": ["type", "args"],
        "additionalProperties": false
    });
    vec![
        ToolDefinition {
            name: EDIT.into(),
            description: "Apply one model edit; optionally coalesce value changes by gesture key."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": command,
                    "coalesce_key": { "type": ["string", "null"] }
                },
                "required": ["command"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: BATCH_EDIT.into(),
            description:
                "Apply a nonempty batch atomically as one undo step after final validation.".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "commands": { "type": "array", "items": command } },
                "required": ["commands"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: UNDO.into(),
            description: "Undo the last edit or transaction.".into(),
            input_schema: json!({ "type": "object", "additionalProperties": false }),
        },
        ToolDefinition {
            name: REDO.into(),
            description: "Redo the most recently undone edit or transaction.".into(),
            input_schema: json!({ "type": "object", "additionalProperties": false }),
        },
        ToolDefinition {
            name: HISTORY_STATE.into(),
            description: "Read the current model and undo/redo depths without modifying history."
                .into(),
            input_schema: json!({ "type": "object", "additionalProperties": false }),
        },
    ]
}

/// Why a history tool call could not be completed.
#[derive(Debug)]
pub enum ToolError {
    /// The requested tool is not part of this surface.
    UnknownTool(String),
    /// The `arguments` object does not match the tool schema.
    InvalidArguments {
        tool: String,
        source: serde_json::Error,
    },
    /// The edit was rejected by the model history.
    History { tool: String, source: HistoryError },
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownTool(name) => write!(f, "unknown history tool: {name}"),
            Self::InvalidArguments { tool, source } => {
                write!(f, "invalid arguments for {tool}: {source}")
            }
            Self::History { tool, source } => write!(f, "{tool} failed: {source}"),
        }
    }
}

impl std::error::Error for ToolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidArguments { source, .. } => Some(source),
            Self::History { source, .. } => Some(source),
            Self::UnknownTool(_) => None,
        }
    }
}

/// Structured result of one history tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryToolResult {
    /// Name of the tool that produced the result.
    pub tool: String,
    /// Whether the model changed; state reads and no-op edits report `false`.
    pub applied: bool,
    /// Model after the call.
    pub model: Model,
    /// Undo steps currently available.
    pub undo_depth: usize,
    /// Redo steps currently available.
    pub redo_depth: usize,
    /// Configured maximum undo steps; zero means history storage is disabled.
    pub history_limit: usize,
    /// What was checked before accepting the resulting state.
    pub validation: String,
}

/// One MCP session's document history. Construct one per document and route
/// all tool calls through it, matching [`History`]'s single-owner contract.
#[derive(Debug)]
pub struct HistorySession {
    history: History,
}

impl HistorySession {
    /// Create a session for an already valid model.
    ///
    /// # Errors
    /// Returns the structural validation error when the model is invalid.
    pub fn new(model: Model, limit: usize) -> Result<Self, HistoryError> {
        Ok(Self {
            history: History::new(model, limit)?,
        })
    }

    /// Read-only access for callers that need the underlying history.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Dispatch one `tools/call` request.
    ///
    /// # Errors
    /// Returns [`ToolError::UnknownTool`], [`ToolError::InvalidArguments`] or
    /// [`ToolError::History`] without changing the model on failure.
    pub fn call(&mut self, tool: &str, arguments: &Value) -> Result<HistoryToolResult, ToolError> {
        match tool {
            EDIT => {
                let args: EditArgs = parse(tool, arguments)?;
                let before = self.history.model().clone();
                self.history
                    .execute(args.command, args.coalesce_key)
                    .map_err(|source| ToolError::History {
                        tool: tool.into(),
                        source,
                    })?;
                Ok(self.result(tool, self.history.model() != &before))
            }
            BATCH_EDIT => {
                let args: BatchArgs = parse(tool, arguments)?;
                let before = self.history.model().clone();
                self.history
                    .execute_batch(args.commands)
                    .map_err(|source| ToolError::History {
                        tool: tool.into(),
                        source,
                    })?;
                Ok(self.result(tool, self.history.model() != &before))
            }
            UNDO => {
                parse::<NoArgs>(tool, arguments)?;
                self.history.undo().map_err(|source| ToolError::History {
                    tool: tool.into(),
                    source,
                })?;
                Ok(self.result(tool, true))
            }
            REDO => {
                parse::<NoArgs>(tool, arguments)?;
                self.history.redo().map_err(|source| ToolError::History {
                    tool: tool.into(),
                    source,
                })?;
                Ok(self.result(tool, true))
            }
            HISTORY_STATE => {
                parse::<NoArgs>(tool, arguments)?;
                Ok(self.result(tool, false))
            }
            _ => Err(ToolError::UnknownTool(tool.into())),
        }
    }

    fn result(&self, tool: &str, applied: bool) -> HistoryToolResult {
        HistoryToolResult {
            tool: tool.into(),
            applied,
            model: self.history.model().clone(),
            undo_depth: self.history.undo_len(),
            redo_depth: self.history.redo_len(),
            history_limit: self.history.limit(),
            validation: validation(tool).into(),
        }
    }
}

fn validation(tool: &str) -> &'static str {
    match tool {
        EDIT | BATCH_EDIT => "structural model validation on the resulting state",
        UNDO | REDO => "restored a previously validated snapshot",
        HISTORY_STATE => "none (read-only)",
        _ => "none",
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    command: Command,
    #[serde(default)]
    coalesce_key: Option<CoalesceKey>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchArgs {
    commands: Vec<Command>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

fn parse<T: DeserializeOwned>(tool: &str, arguments: &Value) -> Result<T, ToolError> {
    let empty = Value::Object(serde_json::Map::new());
    let value = if arguments.is_null() {
        &empty
    } else {
        arguments
    };
    serde_json::from_value(value.clone()).map_err(|source| ToolError::InvalidArguments {
        tool: tool.into(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::{ComponentKind, ValidationError};

    fn session() -> HistorySession {
        let mut model = Model::new("original");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        HistorySession::new(model, 4).unwrap()
    }

    #[test]
    fn edit_undo_redo_round_trip() {
        let mut session = session();
        let edited = session
            .call(
                EDIT,
                &json!({ "command": { "type": "set_value", "args": { "id": "R1", "value": "2k" } } }),
            )
            .unwrap();
        assert!(edited.applied);
        assert_eq!(edited.model.components[0].value, "2k");
        assert_eq!((edited.undo_depth, edited.redo_depth), (1, 0));
        assert_eq!(
            edited.validation,
            "structural model validation on the resulting state"
        );

        let undone = session.call(UNDO, &json!({})).unwrap();
        assert_eq!(undone.model.components[0].value, "1k");
        assert_eq!((undone.undo_depth, undone.redo_depth), (0, 1));
        assert_eq!(
            undone.validation,
            "restored a previously validated snapshot"
        );
        let redone = session.call(REDO, &Value::Null).unwrap();
        assert_eq!(redone.model.components[0].value, "2k");
        assert_eq!((redone.undo_depth, redone.redo_depth), (1, 0));
        assert_eq!(redone.history_limit, 4);
    }

    #[test]
    fn coalesced_edits_are_one_undo_step() {
        let mut session = session();
        let args = |value: &str| {
            json!({
                "command": { "type": "set_value", "args": { "id": "R1", "value": value } },
                "coalesce_key": "drag-1"
            })
        };
        session.call(EDIT, &args("2k")).unwrap();
        session.call(EDIT, &args("3k")).unwrap();
        let state = session.call(HISTORY_STATE, &json!({})).unwrap();
        assert_eq!(state.undo_depth, 1);
        assert!(!state.applied);
        assert_eq!(state.validation, "none (read-only)");
        let undone = session.call(UNDO, &json!({})).unwrap();
        assert_eq!(undone.model.components[0].value, "1k");
    }

    #[test]
    fn failed_batch_leaves_model_and_stacks_untouched() {
        let mut session = session();
        let before = session.history().model().clone();
        let error = session
            .call(
                BATCH_EDIT,
                &json!({
                    "commands": [
                        { "type": "set_value", "args": { "id": "R1", "value": "2k" } },
                        { "type": "remove", "args": "missing" }
                    ]
                }),
            )
            .unwrap_err();
        assert!(matches!(error, ToolError::History { .. }), "{error}");
        assert_eq!(session.history().model(), &before);
        assert_eq!(
            (session.history().undo_len(), session.history().redo_len()),
            (0, 0)
        );

        let empty = session
            .call(BATCH_EDIT, &json!({ "commands": [] }))
            .unwrap_err();
        assert!(matches!(empty, ToolError::History { .. }), "{empty}");
    }

    #[test]
    fn successful_batch_is_one_atomic_step() {
        let mut session = session();
        let result = session
            .call(
                BATCH_EDIT,
                &json!({
                    "commands": [
                        {
                            "type": "set_reference",
                            "args": { "id": "R1", "reference": "" }
                        },
                        {
                            "type": "set_reference",
                            "args": { "id": "R1", "reference": "R2" }
                        },
                        { "type": "set_value", "args": { "id": "R1", "value": "3k" } }
                    ]
                }),
            )
            .unwrap();
        assert_eq!(result.model.components[0].reference, "R2");
        assert_eq!(result.model.components[0].value, "3k");
        assert_eq!(result.undo_depth, 1);
        let undone = session.call(UNDO, &json!({})).unwrap();
        assert_eq!(undone.model.components[0].reference, "R1");
        assert_eq!(undone.model.components[0].value, "1k");
    }

    #[test]
    fn invalid_arguments_and_unknown_tools_do_not_change_history() {
        let mut session = session();
        let before = session.history().model().clone();
        assert!(matches!(
            session.call("simulate", &json!({})),
            Err(ToolError::UnknownTool(_))
        ));
        assert!(matches!(
            session.call(
                EDIT,
                &json!({ "command": { "type": "nope", "args": null } })
            ),
            Err(ToolError::InvalidArguments { .. })
        ));
        assert!(matches!(
            session.call(UNDO, &json!({ "unexpected": true })),
            Err(ToolError::InvalidArguments { .. })
        ));
        assert_eq!(session.history().model(), &before);
        assert_eq!(
            (session.history().undo_len(), session.history().redo_len()),
            (0, 0)
        );
    }

    #[test]
    fn invalid_final_state_is_rejected_without_side_effects() {
        let mut session = session();
        let before = session.history().model().clone();
        let error = session
            .call(
                EDIT,
                &json!({
                    "command": {
                        "type": "add",
                        "args": { "reference": "R1", "id": "R2", "kind": "resistor", "value": "1k" }
                    }
                }),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ToolError::History {
                source: HistoryError::InvalidModel(
                    ValidationError::DuplicateComponentReference { .. }
                ),
                ..
            }
        ));
        assert_eq!(session.history().model(), &before);
        assert_eq!(session.history().undo_len(), 0);
    }

    #[test]
    fn tool_definitions_match_the_dispatch_names() {
        let definitions = tool_definitions();
        let names: Vec<_> = definitions.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(names, [EDIT, BATCH_EDIT, UNDO, REDO, HISTORY_STATE]);
        for tool in definitions {
            assert_eq!(tool.input_schema["type"], "object");
        }
    }
}
