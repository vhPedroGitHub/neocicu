//! Neocicu MCP server (scaffold).
//!
//! Real server (task T-401) uses the `rmcp` SDK over stdio/HTTP and exposes
//! tools like `create_project`, `add_component`, `wire`, `simulate`, `edit`,
//! `place_3d`, `add_mcu`, `run_tests`. See docs/MCP.md.

fn main() {
    eprintln!("neocicu-mcp scaffold; MCP server implemented in task T-401");
    eprintln!("planned transports: stdio, http+sse");
}
