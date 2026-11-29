# OpenCode team workflow

The repository-level OpenCode configuration selects `orchestrator` as the
primary agent (`openai/gpt-6.2-sol`). Specialized subagents are in
`opencode.jsonc`: `dev`, `tester`, `circuit-expert`, `ai-usage`, `reviewer`,
and `pr-coordinator`.

## Running the task queue

Start OpenCode at the repository root and ask the orchestrator to work through
the ready task queue with `/dispatch`. Optionally pass task IDs, such as
`/dispatch T-101 T-102`. It should:

1. Read `tasks/tasks.json`, `tasks/README.md`, `AGENTS.md`, and git status.
2. Choose only `todo` tasks whose dependencies are `done`.
3. Dispatch up to 3–4 independent tasks at a time, avoiding overlapping task
   areas and dependency chains. Give each implementation its own worktree and
   `feature/<id-lower>-<short-name>` branch from `develop`.
4. Coordinate task status/card regeneration centrally; workers must not race
   edits to the shared task queue.
5. Validate each change, obtain independent review, and prepare a focused PR
   against `develop` with `Closes T-XXX`.

The configured worktree parent is `.opencode/worktrees/`. Remote actions
(pushing, creating PRs, merging) require explicit user authorization. The
orchestrator must report what is prepared versus what was actually published.

Free model availability depends on the OpenCode account/provider and can
change. If one of the configured free models is unavailable, select another
enabled lightweight model in `/models` or update that agent's `model` field.
