# Landing page

Static site, **orca.dev-style**: dark `#08090a`, surface `#0e0f11`, muted `#1a1b1e`,
`#f7f8f8`/`#8a8f98`, border `#ffffff14`, radius 12px, **Inter** + **JetBrains Mono**.

- `index.html`, `styles.css`, `app.js`, `assets/`.
- No build step. Core content works without JS; `app.js` only detects the OS and,
  when the GitHub API is reachable, replaces the static Releases links with direct
  latest-release asset links.
- Copy distinguishes **shipped** from **planned**: the preview includes the
  component model, linear DC solver, desktop shell, `.ncic` persistence,
  workspaces, library import, undo/redo and local observability. Schematic
  editing, nonlinear/transient/AC/mixed-signal simulation, MCP tools, MCU
  backends, 3D, installers and signing are roadmap items.
- Releases publish portable `.tar.gz` archives, per-platform `SHA256SUMS` and an
  SBOM. Do not describe them as installers or signed/notarized builds.
- See the [roadmap](https://github.com/vhPedroGitHub/neocicu/blob/develop/PLAN.md),
  [task board](https://github.com/vhPedroGitHub/neocicu/blob/develop/tasks/board.md),
  [task source](https://github.com/vhPedroGitHub/neocicu/blob/develop/tasks/tasks.json)
  and [GitHub Releases](https://github.com/vhPedroGitHub/neocicu/releases) for
  the current boundary.
- Deployed to **GitHub Pages** via `.github/workflows/pages.yml`.

Local preview: `python3 -m http.server -d landing` or `npx serve landing`.

Release asset names in `app.js` must match `.github/workflows/release.yml`.
Changing download detection or the release pipeline belongs to T-804/T-801; do
not fold it into a copy-only change.
