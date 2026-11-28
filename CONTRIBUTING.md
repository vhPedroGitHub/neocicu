# Contributing

Thanks! Neocicu is open source (MIT). 

## Principles

- **Simulation correctness first.** Never fake numbers; cite sources; honest model limits.
- Bounded changes; tests; docs. Match style. No `unsafe` without review. No secrets/proprietary models.

## Start

```bash
git checkout develop && git checkout -b feature/t-xxx-name
cargo test --workspace
```

Read `AGENTS.md`, `docs/GIT-FLOW.md`, `tasks/README.md`.

## Pick a task

`tasks/board.md`. `todo` + deps done. `Closes T-XXX`. PR to `develop`.

## Verify

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## PRs

Template. Reference task. Conventional Commits. CI green. Review.

## Components

New component ⇒ symbol + realistic model + params + test + docs + 3D + footprint + license-clean source.

## Security

Report privately — see `SECURITY.md`. Don't open public issues for vulnerabilities.
