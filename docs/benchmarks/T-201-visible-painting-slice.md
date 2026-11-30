# T-201 visible-painting performance slice

## Scope and method

This slice replaces the per-frame scan over all model components with a
scene-versioned spatial-index lookup. The index maps stable IDs to model-vector
indices; visible indices are sorted into the original model order before
painting, preserving painter/z order. Move ghosts use that same lookup instead
of searching the full component vector per selected item.

Both runs used the same host and isolated `gamescope --backend headless` +
Xwayland path (not the user's desktop), `-W 1280 -H 800`, release profile,
Vulkan/RADV on AMD Radeon Graphics (RADV RENOIR), Mesa 26.2.5-arch1.1,
5000 components, 600 frames/phase, 60 warmup frames, seed 24301. This is not a
physical display or scanout measurement. Gamescope's requested `--stats-path`
did not produce a stats artifact in this environment.

The pre-change capture was made from the committed correctness baseline before
the visible-index optimization; the post-change capture includes the
scene-versioned index lookup. Both captures report 1800 wall-clock frame
interval samples (600 per phase), with warmup excluded. The earlier CPU report
includes one extra terminal `Done` callback in aggregate (`n=1801`); its
per-phase CPU samples are each 600. The corrected harness excludes both
`Warmup` and `Done`, reports 1800 render/UI CPU samples, and records interval
samples against the preceding rendered phase. `ui_cpu_ms` covers this example's
scripted gesture plus `render_workspace`; it is not full `Shell::draw`.

## Results

Milliseconds; p95 and p99 are wall-clock start-to-start intervals except the
CPU columns, which measure CPU time inside `render_workspace`.

| Phase | Before frame p95 / p99 | After frame p95 / p99 | Before render CPU p95 | After render CPU p95 |
|---|---:|---:|---:|---:|
| Aggregate | 50.5817 / 77.9278 | 19.2217 / 21.2667 | 16.3171 | 4.7965 |
| Pan | 57.0303 / 75.0314 | 20.1487 / 21.5400 | 18.5211 | 5.0327 |
| Zoom | 46.1817 / 61.7106 | 18.5197 / 19.6089 | 14.3567 | 4.6724 |
| Drag | 49.8968 / 93.9873 | 17.2680 / 25.2065 | 15.8723 | 4.2671 |

The CPU-render reduction is substantial in this pair of runs, and the frame
intervals also improved. However, aggregate and every phase still exceed the
unchanged 16.667 ms p95 **and** p99 acceptance limits. This is not a 60fps pass.

## Instrumentation and limitations

- `frame_ms` is wall-clock time between `Bench::ui` starts. It includes
  scheduling, egui/eframe work, GPU submission/presentation, and compositor
  pacing; it does not identify missed vsync or actual scanout.
- `cpu_render_ms` is the `render_workspace` call duration. `ui_cpu_ms` measures
  the example's complete `Bench::ui` callback; it is nearly the same as
  `cpu_render_ms` here because the callback is intentionally small. Neither is
  full application `Shell::draw` (dock, project, inspector, activity panels).
- `wgpu` GPU timestamp queries and a separate present duration were not
  available through this eframe harness. Gamescope headless WSI confirmed a
  16.67 ms refresh cycle, but no usable compositor statistics were emitted.
  There is no scanout, missed-vsync, or GPU-time claim.
- The run does not measure `render_project`'s component list. That panel still
  builds labels for every component in its scroll area and warrants a separate
  full-shell/UI virtualization pass.

Raw JSON outputs were captured outside the repository at
`/tmp/opencode/t201-perf/before.json`,
`/tmp/opencode/t201-perf/before.cpu.json`,
`/tmp/opencode/t201-perf/after.json`, and
`/tmp/opencode/t201-perf/after.cpu.json`.
