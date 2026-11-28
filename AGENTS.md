# AGENTS.md — instructions for AI agents working on Neocicu

Neocicu is a cross-platform **pure-Rust** electronics design environment. Read
this before changing anything. (Global rules still apply.)

## What this project is

- Open-source, agent-native alternative for **digital + analog + microcontroller**
  electronics, with **realistic real-time simulation** and **3D design**.
- **Rust** everywhere. GUI = `egui` + `wgpu`. MCP = `rmcp`. No Electron.
- Language for user-facing text in code: English. Project docs: Spanish-friendly
  but code/identifiers English. Keep style consistent with surrounding code.

## Repo layout

- `crates/app` — egui/wgpu desktop binary `neocicu`.
- `crates/model` — core design model (no GUI, no sim deps).
- `crates/schematic` — schematic capture over `model`.
- `crates/sim-core` — analog+digital mixed-signal real-time engine.
- `crates/persistence` — `.ncic` format, libraries, undo journal.
- `crates/mcu` — microcontroller backends + peripherals.
- `crates/d3` — 3D modeling + export.
- `crates/mcp-server` — MCP server binary `neocicu-mcp`.
- `crates/cli` — headless CLI `neocicu-cli`.
- `tasks/` — task queue (`tasks.json` source of truth; generated cards).
- `docs/` — architecture, simulation, MCP, git flow, releasing.
- `landing/` — static marketing site.
- `.github/workflows/` — CI / release / pages.

## Verification (must pass before "done")

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Optional: `cargo doc --no-deps`. Keep `cargo test --workspace` green offline
(scaffold crates add no external deps; when adding deps, pin versions).

## Conventions

- **Simulation correctness is the prime directive.** Never fake results. No test
  that compares a value to itself. A check only counts if it could fail.
- Keep `sim-core` deterministic and reproducible; seed all randomness.
- New component ⇒ symbol + model + realistic parameters + test + docs.
- **Do not** commit secrets, vendor proprietary models without license, or large
  binaries. **Do not** add `unsafe` without justification + review.
- Match existing naming (`snake_case`, crate `neocicu-*`).

## Git flow (see docs/GIT-FLOW.md)

- Branch `feature/<TASK>-<name>` from `develop`; PR to `develop`; `main` = releases.
- **No commits/pushes without explicit request** (per global policy). But tasks
  assume you open PRs; never push to `main`.
- Reference task id; `Closes T-XXX`. Conventional Commits.

## Tasks (see tasks/README.md)

Pick a `todo` task with `deps` done; set `in_progress`; on PR `Closes T-XXX`;
`node scripts/sync-tasks.mjs`. Never pick `blocked`.

When dispatching Orca workers for Neocicu, use `--agent opencode --model`
with an explicit OpenAI model chosen for the task:

- Routine or well-scoped work (docs, fixtures, simple fixes): `openai/gpt-6-luna`.
- Medium-complexity work (bounded features and integrations): `openai/gpt-6.1-terra`.
- Complex work (architecture, numerical solvers, cross-platform GUI): `openai/gpt-6.2-sol`.

Follow any user override. If the selected model is unavailable, report it
rather than silently switching providers.

## Security / honesty

- Report uncertainty. Never invent SPICE parameters, datasheet numbers, or test
  results. Cite source for numeric claims. Realism must be honest about model
  limits. Never silence a failing check.

## Parallel task delivery in Codex

- When asked to run the queue, coordinate using the profiles in `.codex/agents/`.
  Read the queue from `develop` or its active coordination worktree. Check
  `git worktree list` for ongoing work before selecting ready tasks.
- Assign one `dev` agent and one feature worktree per independent task, with up
  to three implementation agents at a time. Reuse existing task worktrees and
  preserve their local changes. Give each agent its task ID, acceptance criteria,
  and worktree path. The coordinator alone updates the queue and runs
  `node scripts/sync-tasks.mjs`.
- Use `ui-expert` for UI design before implementation. Use `tester`, `reviewer`,
  `circuit-expert`, or `ai-usage` for validation as relevant. Run the workspace
  checks before handing off each task. Keep `done` for merged tasks. Use
  `pr-coordinator` when preparing a PR against `develop`.
