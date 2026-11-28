# Security policy

## Reporting

**Do not** open a public issue for vulnerabilities. Use GitHub **Private
vulnerability reporting** (Security tab) or contact maintainers privately.
Provide reproduction, impact, affected versions. We'll acknowledge, triage,
fix, credit (if desired), and disclose responsibly.

## Scope

The app, core crates, MCP server, CLI, file-format parsers, importers, update
mechanism, CI/release. **Untrusted input** (`.ncic`, SPICE, KiCad, vendor
models, firmware, MCP requests) is a key focus — parsers must not panic-as-DoS,
execute code, or escape sandbox. Plugins are sandboxed.

## Supported

Latest `main` + last release. Hardening + supply-chain (T-811): `cargo-audit`,
`cargo-deny`, SBOM, CodeQL, secret scanning, signed releases, safe update
verification.

## Hard lines

Nothing here overrides the project's honesty + safety rules. No silent check
removal. No secret commits.
