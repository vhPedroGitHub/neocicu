# Security policy

## Reporting

Use GitHub **Private vulnerability reporting** (Security tab) or contact
maintainers privately. Keep vulnerability details out of public issues.
Include the affected versions, impact, and enough detail for maintainers to
investigate. We'll acknowledge, triage, fix, credit (if desired), and disclose
responsibly.

## Scope and support

We support the latest `main` and the last release. Security review covers
the app, core crates, MCP server, CLI, file-format parsers, importers, and
build and release workflows. Treat `.ncic`, SPICE, KiCad, vendor models,
firmware, and MCP requests as untrusted inputs. Parsers must handle malformed
input without panicking, executing embedded code, or accessing unauthorized
files.

## Dependency review

Commit `Cargo.lock` and build releases with `--locked`. Review new direct and
transitive dependencies for provenance, maintenance, licensing, and build-time
code. Pin new direct third-party dependencies and review lockfile changes in
dependency update PRs. The allowlists in `deny.toml` admit crates.io and
approved licenses. The bundled font license allowance applies only to
`epaint_default_fonts`. Review duplicate versions reported by cargo-deny
when updating the dependencies that bring them in.

RustSec vulnerabilities, unsoundness advisories, yanked dependencies, and
new unmaintained advisories covered by cargo-deny block the supply-chain job.
Four transitive maintenance advisories have documented exceptions in
`deny.toml`. Cargo-audit continues to report them. Revisit those exceptions
when updating the affected dependencies, and remove them when the dependency
leaves the graph. Any new exception requires maintainer review, the exact
advisory ID, the dependency path, the reason it is safe to defer, and a
condition for removing it.

## CI and release inventory

The supply-chain workflow runs on pull requests and pushes to `main` and
`develop`, weekly from the default branch, and before release publication.
Gitleaks scans all refs in the checked-out repository (`--log-opts=--all`)
with values redacted in its output. Revoke and rotate any exposed credential immediately. A separate
CodeQL workflow runs Rust analysis in GitHub. Keep workflow permissions
minimal and review SHA pins and tool archive digests when upgrading scanners.

Each successful supply-chain run uploads `neocicu-rust-sbom.tar.gz`. Tagged
releases publish the same archive from their supply-chain run with the
binaries. It contains one CycloneDX 1.5 JSON document per workspace crate,
covering all Cargo features and targets, including transitive and build
dependencies. It describes the workspace's resolved Cargo dependencies
and is broader than any single shipped binary.

To reproduce the checks from the workspace root on Linux x86-64 with `jq`:

```bash
security_bin="$(mktemp -d)"
bash scripts/install-supply-chain-tools.sh "$security_bin"
export PATH="$security_bin:$PATH"
gitleaks git --redact --log-opts=--all
cargo audit --deny unsound --deny yanked
cargo deny --locked --all-features check --hide-inclusion-graph
bash scripts/generate-sbom.sh /tmp/neocicu-sbom
```

## Plugin and update requirements

Before enabling third-party plugins, isolate execution with a sandbox, deny
filesystem and network access by default, and grant capabilities explicitly.
Apply resource limits and keep plugin access to project data opt-in.

Before enabling automatic updates (T-803), verify signed release metadata
against a trusted key and check the artifact digest against that metadata
before installation. Reject invalid signatures, mismatched artifacts, and
downgrades outside an explicit rollback flow. Release checksums detect file
corruption. Publisher authentication depends on signing (T-802).
