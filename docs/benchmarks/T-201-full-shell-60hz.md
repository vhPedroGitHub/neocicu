# T-201 opt-in full-shell and 60 Hz compositor-control benchmark

## Modes

`schematic_bench` keeps its existing workspace-only default. The opt-in modes
are:

```sh
# Full Shell::draw path, including menus, toolbar, dock and all visible panels
cargo run --release -p neocicu-app --example schematic_bench -- \
  --full-shell --components 5000 --frames-per-phase 600 --warmup 60 \
  --seed 24301 --out shell-5000.json

# Minimal eframe/wgpu surface control (no Shell, canvas, or model)
cargo run --release -p neocicu-app --example schematic_bench -- \
  --compositor-control --components 0 --frames-per-phase 600 --warmup 60 \
  --seed 24301 --out compositor-control.json
```

Benchmark timing is start-to-start `Bench::ui` wall time, not display scanout.
The primary JSON is schema version 2 and includes seed/workload/phase semantics,
package version, optional `NEOCICU_GIT_HASH`, OS/architecture, logical window
size, pixels-per-point, adapter/backend, summary statistics, and ordered raw
millisecond samples for aggregate and each phase. CPU model is explicitly
reported as unknown when not collected. Set `NEOCICU_GIT_HASH=$(git rev-parse
HEAD)` on the `cargo run` command to record the source revision. Raw samples
allow independent analysis without treating callback timing as presentation.
The full-shell CPU sample times the `Shell::draw` call; workspace CPU is
instrumented around `render_workspace`. Each report includes phases, p95/p99,
number of intervals strictly above 16.667 ms, window logical size,
pixels-per-point, workspace viewport changes, spatial-index rebuilds, visible
components, visible Project rows, and CPU counters.

## 60 Hz same-session control and full-shell capture

Three processes were run sequentially under one isolated Gamescope headless
session, with no window on the active desktop:

```sh
WGPU_BACKEND=vulkan gamescope --backend headless \
  -W 1280 -H 800 -w 1280 -h 800 -r 60 \
  -- sh -c 'schematic_bench --full-shell --components 0 ... &&
           schematic_bench --compositor-control --components 0 ... &&
           schematic_bench --full-shell --components 5000 ...'
```

Host was AMD Radeon Graphics (RADV RENOIR), Vulkan, `radv`, Mesa
26.2.5-arch1.1, on AMD Ryzen 5 5500U with Radeon Graphics, 12 online logical
CPUs, Vulkan instance 1.4.363, Gamescope 3.16.31,
`pixels_per_point=1.000`; Gamescope WSI reported a 16.67 ms refresh cycle.
Release build. Each run used 60 warmups and `n=600` per pan/zoom/drag phase,
`n=1800` aggregate, same seed 24301. `slow` counts are intervals `>16.667 ms`
and do not imply scanout misses.

| Workload | Aggregate p95 / p99 ms | Pan p95 / p99 ms | Zoom p95 / p99 ms | Drag p95 / p99 ms | Slow intervals aggregate |
|---|---:|---:|---:|---:|---:|
| Blank eframe/wgpu control | 17.1041 / 17.2731 | 17.0954 / 17.3590 | 17.1069 / 17.2592 | 17.1128 / 17.2667 | 899 / 1800 |
| Full shell, empty sheet | 17.0515 / 17.2136 | 17.0619 / 17.2172 | 17.0504 / 17.2256 | 17.0494 / 17.1783 | 905 / 1800 |
| Full shell, 5000 components (after list virtualization) | 17.0927 / 17.2814 | 17.0960 / 17.2579 | 17.0728 / 17.2963 | 17.1030 / 17.2360 | 929 / 1800 |

The empty compositor control and the empty/full workloads cluster closely
around the 60 Hz interval, including p95/p99 slightly over target. The required
acceptance remains p95 **and** p99 ≤16.667 ms per phase and aggregate; it is
not met by any run. The counts above 16.667 ms are based on measured callback
start intervals, not a device/compositor dropped-frame counter.

CPU p95/p99 diagnostic timing:

| Workload | `Shell::draw` CPU p95 / p99 ms | `render_workspace` CPU p95 / p99 ms | Bench callback CPU p95 / p99 ms |
|---|---:|---:|---:|
| Blank eframe/wgpu control | n/a | n/a | 0.0082 / 0.0122 |
| Full shell, empty sheet | 0.3609 / 0.3945 | 0.1172 / 0.1402 | 0.3668 / 0.4012 |
| Full shell, 5000 before list virtualization | 13.3453 / 17.3555 | 1.0830 / 1.4189 | 13.3529 / 17.3616 |
| Full shell, 5000 after list virtualization | 1.1308 / 1.2793 | 0.8162 / 0.9732 | 1.1367 / 1.2846 |

## Demonstrated full-shell CPU bottleneck and fix

Before the Project-panel change, the 5000-component `Shell::draw` sample had
aggregate shell CPU p95/p99 **13.3453/17.3555 ms**, versus workspace CPU
**1.0830/1.4189 ms**. Source inspection and the UI workload showed the Project
panel formatting and constructing every component row on every frame. It now
uses `ScrollArea::show_rows`, formatting only visible rows. A post-change run
under the same isolated 60 Hz configuration measured shell CPU p95/p99
**1.1308/1.2793 ms**, workspace CPU **0.8162/0.9732 ms**, and built 25 Project
rows for the 5000-component model (68 visible canvas components). In the
separate pre-change run the frame interval was p95/p99 **17.1135/19.6183 ms**;
post-change same-session frame p95/p99 was **17.0927/17.2814 ms**. Because the
before sample was a separate Gamescope process and the frame p95 changes only
slightly, treat this as CPU evidence for the list optimization, not a
controlled claim that it improved presented frame rate.

The 5000-component canvas spatial index rebuilt once and the canvas viewport
changed eight times in each full-shell run. Those are lifetime counts for the
run, not per-phase rebuild rates; the eight changes include dock/initial
layout settling. After virtualization the component list is bounded by visible
rows rather than model size.

## Remaining limits and artifacts

- Full-shell CPU timing stops after `Shell::draw`; it does not cover eframe
  tessellation, wgpu rendering, submit/present, Gamescope compositor internals,
  or scanout.
- `wgpu` timestamp queries/present timestamps were not wired into eframe.
  Gamescope was invoked with `--stats-path`, but no stats file was produced.
  No compositor drop counter, missed-vsync counter, or scanout measurement is
  claimed. The blank control is a minimal eframe/wgpu workload, not a
  compositor-only process.
- No higher-refresh run was needed; none was used to assess the unchanged 60 Hz
  gate. CPU time is diagnostic only and is not a substitute for frame interval
  acceptance.
- Full-shell pre-virtualization sample was collected in an identical-arguments
  separate Gamescope session; empty shell, blank control, and post-change
  5000-component captures were sequential in the same Gamescope process.

## Proposed hardware-completed presentation protocol

This harness does not currently expose accelerated-output or scanout evidence,
so this protocol is a proposal and no headless or `Shell::draw` result can pass
it. On a target display/GPU host, use the same 5000-component schema, fixed
seed, resolution, refresh rate, and application build for every phase; arrange
for each phase to display unique, externally verifiable content so a completed
presentation can be distinguished from a submitted or repeated frame. Capture
hardware/compositor presentation timestamps or an equivalent validated
presentation-completion signal, and record missed refresh slots and consecutive
refresh gaps.

Acceptance requires at most 1% missed presentation slots, both p95 and p99
presentation intervals no greater than one refresh interval, and no gap longer
than two refresh intervals. Deliberately inject a stall longer than two refresh
intervals as a negative control and verify that the instrumentation fails it.
The evidence must include the device/display configuration, per-phase counts,
unique-content verification, and raw presentation records; CPU draw timings,
headless tests, and compositor-paced frame-loop timing alone are not
substitutes.

Raw captures are outside the repository under `/tmp/opencode/t201-perf/`,
including `same-session-empty.json`, `same-session-control.json`,
`same-session-5000.json`, their `.cpu.json` files, `shell-5000.json` (before
Project virtualization), and `shell-5000-virtualized.json`.
