# Git flow

Trunk-based with `develop`, PR-only. The normal path is feature → `develop` →
release → `main`; small verified feature fixes may also target `main` by
exception (for example PR #27). `main` must always stay releasable.

## Branches

- **`main`** — always releasable; protected; normally merged from `release/*`,
  `hotfix/*`, or release automation, with explicit small feature exceptions.
  Tags `vX.Y.Z` cut from `main`.
- **`develop`** — integration; protected; feature PRs target `develop`.
- **`feature/<TASK-ID>-<name>`** — e.g. `feature/t-301-mna-solver`. From `develop`.
- **`release/X.Y.Z`** — stabilize; PR to `main`; then back-merge to `develop`.
- **`hotfix/<name>`** — from `main`; PR to `main` + back-merge to `develop`.

## Rules

- **No direct pushes** to `main`/`develop`. PR-only. No force-push. No history rewrite on shared branches.
- **One task per PR.** Reference id. `Closes T-XXX`. Conventional Commits
  (`feat(sim-core): ...`, `fix(app): ...`, `docs: ...`, `ci: ...`, `test: ...`).
- **CI must be green** (fmt + clippy + test on linux/win/mac + build + docs).
- Reviews required. `CODEOWNERS`. **Squash or merge** per policy (see below).
- Keep PRs small + bounded. Tasks are sized for one agent.

## Conventional Commits

`feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`,
`chore`, `revert`. `type(scope): subject`. Reference `T-XXX` in body/footer.

## Release

See `docs/RELEASING.md`. `vX.Y.Z` tag → CI cross-platform build → GitHub
Release + portable archives + checksums + SBOM + changelog → **mark tasks done**.
Portable archives (+ Windows `.zip`), SHA-256 checksums and SBOM are
produced by `release.yml` for newly tagged releases (T-801);
signing/notarization remains a target (T-802). Per-OS installers are not
currently shipped; original T-801 installer acceptance is retained (not done)
and a smallest-slice proposal is in `docs/PACKAGING-T801.md`.

## Branch protection (apply once, admin)

```bash
# main
gh api -X PUT repos/:owner/:repo/branches/main/protection \
  -F required_status_checks.strict=true \
  -F required_status_checks.contexts[]=fmt \
  -F required_status_checks.contexts[]=clippy \
  -F required_status_checks.contexts[]=test \
  -F required_status_checks.contexts[]=build \
  -F enforce_admins=true \
  -F required_pull_request_reviews.required_approving_review_count=1 \
  -F required_pull_request_reviews.dismiss_stale_reviews=true \
  -F restrictions= \
  -F allow_force_pushes=false -F allow_deletions=false
# develop (similar; fewer checks OK)
```

Merge strategy: `squash` for `feature/*`, `merge` for `release/*`/`hotfix/*`.
```