# Landing page

Static site, **orca.dev-style**: dark `#08090a`, surface `#0e0f11`, muted `#1a1b1e`,
`#f7f8f8`/`#8a8f98`, border `#ffffff14`, radius 12px, **Inter** + **JetBrains Mono**.

- `index.html`, `styles.css`, `app.js`, `assets/`.
- No build step. Core content works without JS. The product roadmap is aspirational:
  the current `develop` branch contains an early Rust workspace and component
  model, not a finished electronics-design application or the advertised solver,
  MCP, MCU, or 3D workflows.
- See the [roadmap](https://github.com/vhPedroGitHub/neocicu/blob/develop/PLAN.md),
  [task status](https://github.com/vhPedroGitHub/neocicu/blob/develop/tasks/board.md),
  and [GitHub Releases](https://github.com/vhPedroGitHub/neocicu/releases) for
  project progress and any published builds. Do not imply installers are available.
- Deployed to **GitHub Pages** via `.github/workflows/pages.yml`.

Local preview: `python3 -m http.server -d landing` or `npx serve landing`.

Release links point to GitHub Releases; available artifacts depend on published
releases. Do not change download detection or release pipelines as part of T-005.
