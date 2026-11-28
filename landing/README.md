# Landing page

Static site, **orca.dev-style**: dark `#08090a`, surface `#0e0f11`, muted `#1a1b1e`,
`#f7f8f8`/`#8a8f98`, border `#ffffff14`, radius 12px, **Inter** + **JetBrains Mono**.

- `index.html`, `styles.css`, `app.js`, `assets/`.
- No build step. Core content works without JS; `app.js` adds OS detection +
  wires downloads to the latest GitHub Release (falls back to `/releases`).
- **Downloads** per platform: Linux (AppImage/deb/rpm + portable; scaffold ships
  `.tar.gz` now, real packaging in task T-801), Windows (`.msi`/`.exe`/portable),
  macOS Apple Silicon + Intel (`.dmg`/`.app`). Links target `releases/latest`.
- Deployed to **GitHub Pages** via `.github/workflows/pages.yml`.

Local preview: `python3 -m http.server -d landing` or `npx serve landing`.

Download URLs depend on artifact names from `.github/workflows/release.yml`.
See tasks T-005 / T-006 / T-804.
