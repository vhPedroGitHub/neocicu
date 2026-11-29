# T-201 schematic canvas — reproducible 60fps GUI/GPU benchmark

> **Status: harness delivered; frame timing UNVERIFIED in this environment.**
> No headless-as-GPU claims. The numbers below describe *how* to measure, not a
> measured result. Run on a real display + GPU host and record output. T-201
> targets smooth 60fps; that is a goal, **not a verified claim**.

## What is measured

The real `Panel::Workspace` renderer (`neocicu_app::schematic_canvas::render_workspace`)
on the **native eframe + wgpu** backend, over a **representative seeded sheet**,
across three scripted phases. Per-frame wall-clock time is measured with `std::time::Instant` between
frames (ms; includes layout + egui paint + wgpu submit + present); egui
`InputState::stable_dt` is available as a smoothed cross-check. Reported percentiles: **p50 / p95 / p99 / max / mean +
mean FPS**, per phase and aggregate.

- **60fps target:** p95 frame_ms ≤ ~16.6 **and** p99 ≤ ~16.6 on the host; no
  frame stalls from full scene rebuilds. (Target, not verified.)
- Timing is rendering-only; no per-frame simulation (T-201 has none).

## Representative sheet ("size")

`--components N` (default **5000**): mixed `ComponentKind`
(resistor/capacitor/inductor/diode/voltage-source/other ~1/6 each), default
placeholder pins, stable ids `c0..cN`, unique references, placed on a square
grid (spacing 14 mm) + deterministic **seeded jitter** (`--seed`, default
`0x5EED`; xorshift, no external RNG). No electrical content.

## Hardware / backend

- Backend: **`eframe::Renderer::Wgpu`**, platform-native window; wgpu selects
  Vulkan / Metal / DX12 (fallback GL only if no native adapter). Record the
  actual adapter in results (e.g. `vulkaninfo --summary`, `WGPU_BACKEND`,
  `WGPU_ADAPTER_NAME`). Window 1280×800; respect OS HiDPI `pixels_per_point`.
- **This session inventory (not a benchmark result):** Linux, `DISPLAY=:0` +
  `WAYLAND=wayland-1`, `/dev/dri`, Vulkan 1.4.354, integrated **AMD Radeon
  Graphics (RADV RENOIR)**. Frame timing was **not** captured here to avoid
  taking over the user's desktop.
- Record: CPU model, RAM, GPU model + driver, backend, OS, display refresh,
  window size, `pixels_per_point`, build profile `--release`.

## Phases ("pan / zoom / drag")

Deterministic scripted gestures (no real input needed; real GPU output each
frame):

1. **warmup** `--warmup` frames (default 60; not counted).
2. **PAN** `--frames-per-phase` frames (default 600): `camera.pan_by_screen`
   sinusoidal small steps.
3. **ZOOM** `--frames-per-phase` frames: `camera.zoom_to_cursor(center, factor)`
   zoom-to-cursor oscillation.
4. **DRAG** `--frames-per-phase` frames: in-progress rubber-band `Drag::Move`
   on `c0`, rendered ghost + snap preview, **not committed**.

Then emits JSON (stdout + `--out`, default `schematic_bench.json`) and closes.

## Run (release; NOT run by CI; requires display + GPU; not headless-as-GPU)

```sh
# build + run on a machine with a real display + GPU; does NOT steal input:
cargo run --release -p neocicu-app --example schematic_bench -- \
    --components 5000 --frames-per-phase 600 --warmup 60 \
    --seed 24301 --out bench-5000.json
```

Larger stress: `--components 20000`. Compare p95/p99 vs 16.6ms.

## What makes it 60fps-minded (see `neocicu-schematic` + `schematic_canvas`)

- egui `Painter`; **cached `SpatialIndex`** rebuilt only on `scene_version`
  change; **viewport culling**; **grid tiling + pixel rounding**; **LOD** at
  low zoom; no per-frame scene rebuild; no allocations added in hot loop; no
  async in paint; **`request_repaint` only during active drag**; no per-frame
  sim-core; deterministic; no unbounded history growth.

## Compile check (does not measure GPU)

```sh
cargo check -p neocicu-app --example schematic_bench
```

## Required gate (must still pass)

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

## Warmup instrumentation

**Warmup frames are excluded from ALL statistics** (aggregate `all` + per-phase),
not just per-phase. (Previously `all` included warmup, e.g. `n=1860` for
60 + 3×600; fixed to `n=1800`.)

## CPU vs compositor vs GPU (what's measured, what's not)

Reported separately:
- `frame_ms`: wall-clock **between frames** (`Instant`) = total frame interval,
  **compositor-paced** (quantized to display refresh, e.g. 16.67 ms @60 Hz;
  gamescope/Xwayland scheduling; one missed vsync ≈ +16.67 ms) + app CPU +
  **GPU submit/present**. `p50/p95/p99` here are frame intervals, NOT CPU work.
- `cpu_render_ms` (`*.cpu.json`): **CPU time inside `render_workspace`** only
  (layout + egui shape building). Excludes GPU render + `wgpu` present + egui
  post + compositor + vsync. **CPU render vs frame interval splits app CPU from
  the rest.**
- **GPU time is NOT separately measured** (no `wgpu` `TIMESTAMP_QUERY` wiring
  in eframe). `frame_ms − cpu_render_ms − vsync` = GPU + present + compositor
  pacing; **compositor pacing is not separated from GPU work** without
  compositor-side stats. Not claimed. **No headless-as-GPU claims.**
- **GPU adapter confirmed** via `wgpu::Adapter::get_info()` (name, `Backend`,
  `DeviceType`, driver, vendor/device ids) in `gpu` + stderr.

## Rendering profiling + demonstrable bottlenecks removed (T-201)

Profile findings (release build; 5000-component sheet; per-frame):
- **Was cloning `Model` + `Scene` every frame** (`model.clone()`/`scene.clone()`
  before painting; ~5000 components + pins + `BTreeMap` copied per frame) →
  **removed**; paint now **borrows** `&Model`/`&Scene`. (CPU render ~10→~5 ms.)
- **Was cloning `ComponentId` + `PinId`→`String` per pin per frame** for
  pending-pin compare → **removed**; compare by reference.
- **Cached `SpatialIndex` rebuilt only on `scene_version` change**; viewport
  **culling**; **not rebuilt per frame**; cached index NOT invalidated by
  drag-ghost rendering; `request_repaint` only when needed.
- Remaining per-frame CPU ~4–6 ms (grid + culling + pin/shape emit). **No
  per-frame sim.** No behavior/quality change (snap/multi-select/undo/persist
  unaffected; 195 tests green).

## Honest result (this host; NOT a pass; target NOT relaxed)

Isolated **`gamescope --backend headless`** + Xwayland + **Vulkan/RADV**
(AMD Radeon RENOIR, Mesa 26.2.5), 1280×800, 60 Hz, release, `n=1800`.
Same hardware + same `5000 / frames_per_phase=600 / warmup=60 / seed=24301`.
**Note:** original report used isolated **gamescope Xwayland**, not
`--backend headless`; per-phase `n=600` comparable, exact compositor path may
differ. **Not claiming identical config**, **not claiming 60fps pass.**

| phase | orig p95 (ms) | this p95 (ms) | this p99 (ms) | CPU p95 (ms) |
|-------|---------------|---------------|---------------|--------------|
| pan   | 26.28 | ~20.8 | ~25.2 | ~5.8 |
| zoom  | 21.18 | ~18.7 | ~20.0 | ~5.2 |
| drag  | 40.36 | ~17.1 | ~17.5 | ~4.7 |

**Conclusion:** drag regression removed; pan/zoom slightly better; **still
above 16.6 ms at p95** (pan/zoom ~18.7–20.8, drag ~17.1) → **target NOT met**;
**not claimed**. CPU render ~5 ms; residual = GPU + present + **compositor
pacing** + vsync. Original per-phase `n=600`; original `all` had `n=1860`
warmup bug (fixed). No headless-as-GPU; no window opened on user's desktop.

## Honesty

No frame-time number is claimed in this doc. "Smooth 60fps" is the T-201 goal;
**measure with the harness above on target hardware**. Headless CPU checks
(`cargo test`, schematic unit tests, `SpatialIndex` culling tests) prove
correctness, **not** GPU frame rate.
