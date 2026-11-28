# Observability policy

The CLI scaffold provides local diagnostics as described below. The remaining
guidance applies to future implementation across the project.

## Current CLI behavior

- Logging is disabled by default. `--verbose` enables events through DEBUG;
  two or more occurrences enable TRACE. Flags after `--` are not interpreted.
- Events use `tracing` and are written only to stderr, without timestamps;
  stdout remains reserved for results. The scaffold does not echo arguments.
- The CLI installs a panic hook that prints a fixed generic failure message to
  stderr, even when logging is disabled. It omits the panic payload and
  location, and does not catch the panic or turn a failure into success.
- Current events contain only fixed lifecycle information. Future call sites
  must not add paths, user arguments, payloads, secrets or other sensitive data.
  There is no telemetry or network transmission.
- GUI and MCP do not yet install this subscriber or panic hook. In particular,
  MCP stdout and diagnostic behavior are unchanged; this CLI-only work does not
  establish project-wide observability. T-010 remains open for that scope.

## Logging

- Use structured, contextual events for operationally useful state transitions
  and failures. Prefer stable event names and fields over ad-hoc prose.
- Log at the narrowest useful level: errors for failed operations, warnings for
  recoverable problems, informational events for important lifecycle changes,
  and debug/trace detail only when it materially helps diagnosis.
- Keep logs deterministic where practical and avoid flooding hot simulation
  loops. Do not log every timestep or component update by default.
- Include relevant operation or subsystem context, but do not dump full designs,
  document contents, or opaque payloads to make an event appear informative.

## Errors and panics

- Return typed/contextual errors across expected failure paths. Preserve the
  underlying cause when adding context, and give users actionable messages
  without exposing internal paths or sensitive data.
- Recoverable errors should be reported at the boundary that can act on them;
  avoid logging the same propagated failure at every layer.
- Unexpected panics are defects, not ordinary control flow. Any future
  top-level panic reporting should preserve diagnostic value while avoiding
  sensitive payloads, and must not imply that the operation succeeded.

## Privacy and security

- Treat project designs, file paths, usernames, machine identifiers, network
  details, and user-provided MCP data as potentially sensitive.
- Do not log secrets, credentials, tokens, private design content, or complete
  MCP request/response bodies. Redact or omit sensitive fields before logging.
- Keep diagnostic output local by default; disclose and obtain consent before
  introducing telemetry or transmitting diagnostics.
- Tests should verify that sensitive values are not included in diagnostic
  output when logging or reporting features are implemented.
