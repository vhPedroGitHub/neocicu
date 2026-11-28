# Tasks

This is the **task queue for different agents**. The source of truth is
[`tasks.json`](tasks.json); one markdown card per task is generated into
`tasks/<id>.md`; an overview is in [`board.md`](board.md).

## Picking work

1. Choose a `todo` task whose `deps` are all `done`.
2. Set `"status": "in_progress"`, run `node scripts/sync-tasks.mjs`.
3. Branch `feature/<id-lower>-<short-name>` from `develop`.
4. Implement only this task; keep changes bounded.
5. Satisfy every acceptance criterion; verify with:
   `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
6. Open a PR to `develop`, reference the task id, and in the PR body add
   `Closes T-XXX` so the release tooling can mark it done.
7. On merge, the task is `done`.

## Task format (`tasks.json`)

```json
{
  "id": "T-301",
  "title": "...",
  "phase": 3,
  "track": "sim",
  "agent": "core-sim",
  "priority": "P0",
  "status": "todo",
  "deps": ["T-112"],
  "area": ["crates/sim-core"],
  "description": "...",
  "acceptance": ["..."]
}
```

- `status`: `todo | in_progress | blocked | in_review | done`
- `priority`: `P0` (critical path) .. `P2` (nice-to-have)
- `agent`: suggested specialist role (see `agents` list in `tasks.json`).
- Regenerate cards/board: `node scripts/sync-tasks.mjs`.

## Tooling

- `node scripts/sync-tasks.mjs` — regenerate `tasks/*.md` + `board.md`.
- `node scripts/mark-tasks.mjs "Closes T-101, Closes T-302"` — mark tasks done
  (used by the release workflow; only closing keywords count).
