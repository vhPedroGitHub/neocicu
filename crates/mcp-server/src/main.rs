//! Neocicu MCP server (scaffold).
//!
//! Real server (task T-401) uses the `rmcp` SDK over stdio/HTTP and exposes
//! tools like `create_project`, `add_component`, `wire`, `simulate`, `edit`,
//! `place_3d`, `add_mcu`, `run_tests`. See docs/MCP.md.

fn main() {
    neocicu_observability::install_panic_hook("neocicu-mcp");
    let level = neocicu_observability::verbosity(std::env::args_os().skip(1));
    if neocicu_observability::init_logging(level).is_err() {
        eprintln!("neocicu-mcp: unable to initialize local logging");
        std::process::exit(1);
    }
    neocicu_observability::lifecycle(tracing::Level::INFO, "mcp.start", "MCP entrypoint started");
    neocicu_observability::lifecycle(
        tracing::Level::DEBUG,
        "mcp.scaffold",
        "MCP scaffold selected",
    );
    neocicu_observability::lifecycle(tracing::Level::TRACE, "mcp.ready", "MCP scaffold ready");
    eprintln!("neocicu-mcp scaffold; MCP server implemented in task T-401");
    eprintln!("planned transports: stdio, http+sse");
}
