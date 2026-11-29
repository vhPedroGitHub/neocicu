//! Transport-independent MCP tool surface for Neocicu.
//!
//! Task T-401 owns the actual `rmcp` stdio/HTTP server. This crate exposes the
//! history tools as plain `tools/call`-shaped handlers so that server can
//! register them without duplicating transaction or undo/redo logic.

pub mod history_tools;
