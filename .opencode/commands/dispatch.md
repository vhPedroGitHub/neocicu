---
description: Plan and execute a bounded parallel batch from the Neocicu task queue
agent: orchestrator
---

Coordinate Neocicu task delivery using the workflow in your system instructions
and `tasks/README.md`.

Scope: $ARGUMENTS

If scope is empty, inspect `tasks/tasks.json` and choose the highest-priority
ready tasks (`todo` with all dependencies `done`). If scope names task IDs,
work only on those IDs and verify they are ready first. Propose a batch of at
most 3–4 non-overlapping tasks, then dispatch implementation to separate
`dev` child sessions in isolated git worktrees/feature branches. If any task
cannot safely be isolated, do not run it in parallel. Coordinate the shared
task-status updates centrally. For each completed task, run the required
workspace checks, use relevant specialist reviewers, and prepare a PR body
targeting `develop` with `Closes T-XXX`. Ask before any push, remote PR
creation, or merge. Report each task's branch, checks, PR readiness, and
blockers; do not claim remote actions occurred unless verified.
