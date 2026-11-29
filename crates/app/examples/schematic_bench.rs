//! Reproducible release-mode GUI/GPU benchmark for the T-201 schematic canvas.
//!
//! Builds a representative seeded sheet, runs scripted **pan / zoom / drag**
//! phases through the real `Panel::Workspace` renderer (`render_workspace`)
//! on the native eframe/wgpu backend, measures per-frame time
//! (`egui::InputState::stable_dt`, wall-clock between frames) and reports
//! **p50 / p95 / p99** milliseconds + mean + FPS. Output JSON to stdout and
//! `--out <path>` (default `schematic_bench.json`).
//!
//! Run (NOT done in CI; needs a display + GPU; does not steal input):
//!
//! ```sh
//! cargo run --release -p neocicu-app --example schematic_bench -- \
//!     --components 5000 --frames-per-phase 600 --warmup 60 --out bench.json
//! ```
//!
//! See `docs/benchmarks/T-201-schematic-canvas-60fps.md`. **No headless-as-GPU
//! claims**: this measures the real egui+wgpu window on the host hardware.
//! 60fps target = p95 frame_ms <= ~16.6 (and ideally p99 <= ~16.6).
//!
//! Scripted phases (no real user input required; camera/drag driven
//! deterministically; still renders real GPU output each frame):
//!   1. warmup   2. PAN   3. ZOOM (to-cursor)   4. DRAG (rubber-band move)

use std::collections::VecDeque;
use std::time::Instant;

use eframe::egui;
use neocicu_app::app::Shell;
use neocicu_app::schematic_canvas::{render_workspace, ActivityLog};
use neocicu_model::{Component, ComponentKind, Model};
use neocicu_schematic::{layout::default_pins, Canvas, Drag, Point, SchematicHistory};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Warmup,
    Pan,
    Zoom,
    Drag,
    Done,
}

impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Warmup => "warmup",
            Self::Pan => "pan",
            Self::Zoom => "zoom",
            Self::Drag => "drag",
            Self::Done => "done",
        }
    }
}

struct Bench {
    history: Option<SchematicHistory>,
    canvas: Canvas,
    shell: Option<Shell>,
    compositor_control: bool,
    activity: ActivityLog,
    components: usize,
    frames_per_phase: usize,
    warmup: usize,
    phase: Phase,
    frame_in_phase: usize,
    /// per-phase samples (ms).
    samples: Vec<f32>,
    pan_samples: Vec<f32>,
    zoom_samples: Vec<f32>,
    drag_samples: Vec<f32>,
    /// CPU time spent inside `render_workspace` per frame (excl. GPU+present+vsync).
    cpu_pan: Vec<f32>,
    cpu_zoom: Vec<f32>,
    cpu_drag: Vec<f32>,
    cpu_all: Vec<f32>,
    cpu_shell_pan: Vec<f32>,
    cpu_shell_zoom: Vec<f32>,
    cpu_shell_drag: Vec<f32>,
    cpu_shell_all: Vec<f32>,
    ui_cpu_pan: Vec<f32>,
    ui_cpu_zoom: Vec<f32>,
    ui_cpu_drag: Vec<f32>,
    ui_cpu_all: Vec<f32>,
    last_frame: Option<Instant>,
    out_path: String,
    reported: bool,
    seed: u64,
    drag_origin: Point,
    /// captured real GPU adapter info (name/backend/type/driver).
    adapter: Option<String>,
}

impl Bench {
    fn canvas_mut(&mut self) -> &mut Canvas {
        self.shell
            .as_mut()
            .map(Shell::benchmark_canvas_mut)
            .unwrap_or(&mut self.canvas)
    }

    fn canvas(&self) -> &Canvas {
        self.shell
            .as_ref()
            .map(|shell| {
                // Shell does not expose production state; benchmark counters
                // are available through a narrow diagnostic accessor.
                shell.benchmark_canvas()
            })
            .unwrap_or(&self.canvas)
    }

    fn push_sample(&mut self, phase: Phase, ms: f32) {
        // Warmup frames are NOT counted in any reported statistic.
        if matches!(phase, Phase::Warmup | Phase::Done) {
            return;
        }
        match phase {
            Phase::Pan => self.pan_samples.push(ms),
            Phase::Zoom => self.zoom_samples.push(ms),
            Phase::Drag => self.drag_samples.push(ms),
            _ => {}
        }
        self.samples.push(ms);
    }
}

/// Deterministic seeded grid placement. No RNG dep; xorshift.
fn seeded(seed: u64) -> impl FnMut() -> f32 {
    let mut s = seed | 1;
    move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s % 10_000) as f32) / 10_000.0
    }
}

fn kind_for(i: usize) -> ComponentKind {
    match i % 6 {
        0 => ComponentKind::Resistor,
        1 => ComponentKind::Capacitor,
        2 => ComponentKind::Inductor,
        3 => ComponentKind::Diode,
        4 => ComponentKind::VoltageSource,
        _ => ComponentKind::Other,
    }
}

/// Representative sheet: `n` components on a grid + jitter, mixed kinds,
/// default placeholder pins, stable ids/references. No electrical semantics.
fn representative_sheet(n: usize, seed: u64) -> SchematicHistory {
    let mut model = Model::new("bench-sheet");
    let cols = ((n as f32).sqrt().ceil() as usize).max(1);
    let mut rng = seeded(seed);
    let mut positions = Vec::with_capacity(n);
    for i in 0..n {
        let kind = kind_for(i);
        let letter = match kind {
            ComponentKind::Resistor => "R",
            ComponentKind::Capacitor => "C",
            ComponentKind::Inductor => "L",
            ComponentKind::Diode => "D",
            ComponentKind::VoltageSource => "V",
            _ => "X",
        };
        let reference = format!("{letter}{i}");
        let id = format!("c{i}");
        let component = Component::new(reference, kind, "1k")
            .with_id(id)
            .with_pins(default_pins(kind));
        let col = i % cols;
        let row = i / cols;
        let spacing = 14.0;
        let jx = rng() * 2.0 - 1.0;
        let jy = rng() * 2.0 - 1.0;
        positions.push(Point::new(
            col as f32 * spacing + jx,
            row as f32 * spacing + jy,
        ));
        model.components.push(component);
    }
    let mut history = SchematicHistory::new(model, 16).expect("valid sheet");
    // scene setup through the versioned `execute_canvas` (no unversioned scene_mut)
    history
        .execute_canvas(vec![], |scene| {
            for (i, p) in positions.iter().enumerate() {
                scene.set_position(neocicu_model::ComponentId::from(format!("c{i}")), *p);
            }
        })
        .expect("scene setup");
    // fit camera to content once
    history
}

fn cpu_report(b: &Bench) -> String {
    let mut out = String::from("{\"kind\":\"cpu_render_ms\",\"note\":\"CPU inside render_workspace; frame interval also includes GPU submit/present + compositor/vsync pacing\"");
    out.push_str(&format!(",\"all\":{}", stats(&b.cpu_all).to_json()));
    out.push_str(&format!(",\"pan\":{}", stats(&b.cpu_pan).to_json()));
    out.push_str(&format!(",\"zoom\":{}", stats(&b.cpu_zoom).to_json()));
    out.push_str(&format!(",\"drag\":{}", stats(&b.cpu_drag).to_json()));
    out.push_str(&format!(",\"ui_all\":{}", stats(&b.ui_cpu_all).to_json()));
    out.push_str(&format!(",\"ui_pan\":{}", stats(&b.ui_cpu_pan).to_json()));
    out.push_str(&format!(",\"ui_zoom\":{}", stats(&b.ui_cpu_zoom).to_json()));
    out.push_str(&format!(",\"ui_drag\":{}", stats(&b.ui_cpu_drag).to_json()));
    out.push_str(&format!(
        ",\"shell_all\":{}",
        stats(&b.cpu_shell_all).to_json()
    ));
    out.push_str(&format!(
        ",\"shell_pan\":{}",
        stats(&b.cpu_shell_pan).to_json()
    ));
    out.push_str(&format!(
        ",\"shell_zoom\":{}",
        stats(&b.cpu_shell_zoom).to_json()
    ));
    out.push_str(&format!(
        ",\"shell_drag\":{}",
        stats(&b.cpu_shell_drag).to_json()
    ));
    let perf = b.canvas().perf;
    out.push_str(&format!(
        ",\"viewport_changes\":{},\"index_rebuilds\":{},\"last_visible_components\":{},\"last_project_rows\":{},\"last_workspace_cpu_ms\":{:.4}",
        perf.viewport_changes,
        perf.index_rebuilds,
        perf.last_visible_components,
        perf.last_project_rows,
        perf.last_workspace_cpu.as_secs_f32() * 1000.0
    ));
    out.push('}');
    out
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((p / 100.0) * (sorted.len() as f32 - 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn stats(samples: &[f32]) -> serde_json_shim::Stats {
    let mut s = samples.to_vec();
    s.sort_by(f32::total_cmp);
    let n = s.len();
    let sum: f32 = s.iter().sum();
    let mean = if n > 0 { sum / n as f32 } else { 0.0 };
    serde_json_shim::Stats {
        n,
        mean_ms: mean,
        p50_ms: percentile(&s, 50.0),
        p95_ms: percentile(&s, 95.0),
        p99_ms: percentile(&s, 99.0),
        max_ms: s.last().copied().unwrap_or(0.0),
        fps_mean: if mean > 0.0 { 1000.0 / mean } else { 0.0 },
        samples_slow_count: samples.iter().filter(|&&ms| ms > 16.667).count(),
    }
}

fn raw_samples(samples: &[f32]) -> String {
    let values = samples
        .iter()
        .map(|sample| format!("{sample:.4}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("[{values}]")
}

fn json_string(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .chars()
            .flat_map(char::escape_default)
            .collect::<String>()
    )
}

fn host_cpu() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
            if let Some(model) = info.lines().find_map(|line| {
                line.strip_prefix("model name\t: ")
                    .or_else(|| line.strip_prefix("Hardware\t: "))
            }) {
                return model.to_string();
            }
        }
    }
    "unknown (not collected)".to_string()
}

/// Tiny local JSON emitter (no extra dep needed in example).
mod serde_json_shim {
    #[derive(Debug)]
    pub struct Stats {
        pub n: usize,
        pub mean_ms: f32,
        pub p50_ms: f32,
        pub p95_ms: f32,
        pub p99_ms: f32,
        pub max_ms: f32,
        pub fps_mean: f32,
        pub samples_slow_count: usize,
    }
    impl Stats {
        pub fn to_json(&self) -> String {
            format!(
                "{{\"n\":{},\"mean_ms\":{:.4},\"p50_ms\":{:.4},\"p95_ms\":{:.4},\"p99_ms\":{:.4},\"max_ms\":{:.4},\"fps_mean\":{:.3}}}",
                self.n, self.mean_ms, self.p50_ms, self.p95_ms, self.p99_ms, self.max_ms, self.fps_mean
            )
        }

        pub fn to_frame_json(&self) -> String {
            let mut json = self.to_json();
            json.pop();
            json.push_str(&format!(
                ",\"slow_frames_gt_16_667_ms\":{}}}",
                self.samples_slow_count
            ));
            json
        }
    }
}

impl eframe::App for Bench {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ui_start = Instant::now();
        // confirm selected GPU adapter once (real backend, not assumed)
        if self.adapter.is_none() {
            self.adapter = frame.wgpu_render_state().map(|rs| {
                let i = rs.adapter.get_info();
                format!(
                    "name={} backend={:?} device_type={:?} driver={} driver_info={} vendor=0x{:x} device=0x{:x}",
                    i.name, i.backend, i.device_type, i.driver, i.driver_info, i.vendor, i.device
                )
            });
            if let Some(a) = &self.adapter {
                eprintln!("[schematic_bench] GPU adapter: {a}");
            }
        }
        // frame timing
        let now = Instant::now();
        if let Some(prev) = self.last_frame {
            let ms = now.duration_since(prev).as_secs_f32() * 1000.0;
            // Attribute the start-to-start interval to the previous frame's
            // phase (the phase active when that preceding UI call rendered).
            self.push_sample(self.phase, ms);
        }
        self.last_frame = Some(now);

        // advance phase
        match self.phase {
            Phase::Warmup => {
                if self.frame_in_phase >= self.warmup {
                    self.phase = Phase::Pan;
                    self.frame_in_phase = 0;
                }
            }
            Phase::Pan | Phase::Zoom | Phase::Drag => {
                if self.frame_in_phase >= self.frames_per_phase {
                    self.phase = match self.phase {
                        Phase::Pan => Phase::Zoom,
                        Phase::Zoom => Phase::Drag,
                        Phase::Drag => Phase::Done,
                        _ => Phase::Done,
                    };
                    self.frame_in_phase = 0;
                }
            }
            Phase::Done => {}
        }

        let viewport = ui.ctx().content_rect();
        let world_center = Point::new(viewport.center().x, viewport.center().y);
        let screen_rect = neocicu_schematic::Rect::from_corners(
            Point::new(viewport.min.x, viewport.min.y),
            Point::new(viewport.max.x, viewport.max.y),
        );

        // scripted deterministic gestures
        let phase = self.phase;
        let frame_in_phase = self.frame_in_phase;
        let origin = self.drag_origin;
        let canvas = self.canvas_mut();
        match phase {
            Phase::Pan => {
                let t = frame_in_phase as f32;
                canvas
                    .camera
                    .pan_by_screen(Point::new(1.5 * (t * 0.1).sin(), 1.0 * (t * 0.07).cos()));
            }
            Phase::Zoom => {
                let t = frame_in_phase as f32;
                let factor = 1.0 + 0.01 * (t * 0.05).sin();
                canvas
                    .camera
                    .zoom_to_cursor(world_center, factor, screen_rect);
            }
            Phase::Drag => {
                let t = frame_in_phase as f32;
                // rubber-band move of first component (ghost only; no commit)
                canvas.drag = Drag::Move {
                    start_world: origin,
                    current_world: origin
                        .add(Point::new(3.0 * (t * 0.03).sin(), 3.0 * (t * 0.03).cos())),
                    origins: vec![(neocicu_model::ComponentId::from("c0"), origin)],
                };
            }
            _ => {}
        }
        let _ = canvas;

        let render_start = Instant::now();
        if self.compositor_control {
            ui.painter().rect_filled(
                ui.max_rect(),
                egui::CornerRadius::ZERO,
                egui::Color32::from_rgb(20, 22, 26),
            );
        } else if let Some(shell) = self.shell.as_mut() {
            shell.draw(ui);
        } else {
            render_workspace(ui, &mut self.history, &mut self.canvas, &mut self.activity);
        }
        let cpu_ms = render_start.elapsed().as_secs_f32() * 1000.0;
        let workspace_cpu_ms = self.canvas().perf.last_workspace_cpu.as_secs_f32() * 1000.0;
        // The scripted gesture and render below use the post-transition phase.
        // Attribute CPU to that phase, not the phase observed at UI entry.
        if !self.compositor_control {
            self.push_cpu_sample(self.phase, workspace_cpu_ms);
        }
        if self.shell.is_some() {
            self.push_shell_cpu_sample(self.phase, cpu_ms);
        }
        self.push_ui_cpu_sample(self.phase, ui_start.elapsed().as_secs_f32() * 1000.0);

        self.frame_in_phase += 1;

        if self.phase == Phase::Done && !self.reported {
            self.reported = true;
            let report = format!(
                "{{\"schema_version\":2,\"mode\":\"{}\",\"components\":{},\"frames_per_phase\":{},\"warmup\":{},\"seed\":{},\"workload\":\"seeded mixed-component schematic; scripted pan/zoom/drag\",\"phase_semantics\":\"frame_ms is start-to-start Bench::ui interval attributed to preceding rendered phase; warmup excluded\",\"build\":{{\"version\":\"{}\",\"git_hash\":{} }},\"host\":{{\"os\":\"{}\",\"arch\":\"{}\",\"cpu\":{}}},\"window\":{{\"logical\":\"1280x800\",\"pixels_per_point\":{:.3}}},\"refresh_target_hz\":60,\"backend\":\"eframe/wgpu (native)\",\"gpu\":{},\"phase\":\"{}\",\"all\":{},\"pan\":{},\"zoom\":{},\"drag\":{},\"raw_samples_ms\":{{\"all\":{},\"pan\":{},\"zoom\":{},\"drag\":{}}},\"target_frame_ms\":16.667,\"notes\":\"No scanout/GPU timestamp claim; cpu JSON separates render_workspace, full Shell::draw and callback\"}}",
                 if self.compositor_control { "compositor-control" } else if self.shell.is_some() { "full-shell" } else { "workspace" },
                 self.components,
                 self.frames_per_phase,
                 self.warmup,
                 self.seed,
                 env!("CARGO_PKG_VERSION"),
                 option_env!("NEOCICU_GIT_HASH").map(|hash| format!("\"{hash}\"")).unwrap_or_else(|| "null".to_string()),
                 std::env::consts::OS,
                 std::env::consts::ARCH,
                 json_string(&host_cpu()),
                 ui.ctx().pixels_per_point(),
                 json_string(self.adapter.as_deref().unwrap_or("unknown")),
                 self.phase.label(),
                 stats(&self.samples).to_frame_json(),
                 stats(&self.pan_samples).to_frame_json(),
                 stats(&self.zoom_samples).to_frame_json(),
                 stats(&self.drag_samples).to_frame_json(),
                 raw_samples(&self.samples),
                 raw_samples(&self.pan_samples),
                 raw_samples(&self.zoom_samples),
                 raw_samples(&self.drag_samples),
            );
            // split CPU render vs frame-interval (compositor pacing + GPU + present)
            println!("{report}");
            let _ = std::fs::write(&self.out_path, &report);
            let cpu = cpu_report(self);
            println!("{cpu}");
            let _ = std::fs::write(
                format!("{}.cpu.json", self.out_path.trim_end_matches(".json")),
                &cpu,
            );
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // keep rendering
        ui.ctx().request_repaint();
    }
}

impl Bench {
    fn push_cpu_sample(&mut self, phase: Phase, ms: f32) {
        if matches!(phase, Phase::Warmup | Phase::Done) {
            return;
        }
        match phase {
            Phase::Pan => self.cpu_pan.push(ms),
            Phase::Zoom => self.cpu_zoom.push(ms),
            Phase::Drag => self.cpu_drag.push(ms),
            _ => {}
        }
        self.cpu_all.push(ms);
    }

    fn push_shell_cpu_sample(&mut self, phase: Phase, ms: f32) {
        if matches!(phase, Phase::Warmup | Phase::Done) {
            return;
        }
        match phase {
            Phase::Pan => self.cpu_shell_pan.push(ms),
            Phase::Zoom => self.cpu_shell_zoom.push(ms),
            Phase::Drag => self.cpu_shell_drag.push(ms),
            _ => return,
        }
        self.cpu_shell_all.push(ms);
    }

    fn push_ui_cpu_sample(&mut self, phase: Phase, ms: f32) {
        if matches!(phase, Phase::Warmup | Phase::Done) {
            return;
        }
        match phase {
            Phase::Pan => self.ui_cpu_pan.push(ms),
            Phase::Zoom => self.ui_cpu_zoom.push(ms),
            Phase::Drag => self.ui_cpu_drag.push(ms),
            _ => return,
        }
        self.ui_cpu_all.push(ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench() -> Bench {
        Bench {
            history: None,
            canvas: Canvas::new(),
            shell: None,
            compositor_control: false,
            activity: VecDeque::new(),
            components: 5000,
            frames_per_phase: 600,
            warmup: 60,
            phase: Phase::Warmup,
            frame_in_phase: 0,
            samples: Vec::new(),
            pan_samples: Vec::new(),
            zoom_samples: Vec::new(),
            drag_samples: Vec::new(),
            cpu_pan: Vec::new(),
            cpu_zoom: Vec::new(),
            cpu_drag: Vec::new(),
            cpu_all: Vec::new(),
            cpu_shell_pan: Vec::new(),
            cpu_shell_zoom: Vec::new(),
            cpu_shell_drag: Vec::new(),
            cpu_shell_all: Vec::new(),
            ui_cpu_pan: Vec::new(),
            ui_cpu_zoom: Vec::new(),
            ui_cpu_drag: Vec::new(),
            ui_cpu_all: Vec::new(),
            last_frame: None,
            out_path: String::new(),
            reported: false,
            seed: 24301,
            drag_origin: Point::ZERO,
            adapter: None,
        }
    }

    #[test]
    fn phase_samples_use_rendered_phase_and_exclude_boundaries() {
        let mut bench = bench();
        // A frame interval ending at the transition belongs to the phase that
        // rendered the preceding frame, not the next phase.
        bench.push_sample(Phase::Pan, 16.0);
        bench.push_sample(Phase::Zoom, 17.0);
        bench.push_sample(Phase::Warmup, 18.0);
        bench.push_sample(Phase::Done, 19.0);
        bench.push_cpu_sample(Phase::Pan, 4.0);
        bench.push_cpu_sample(Phase::Done, 5.0);
        assert_eq!(bench.samples, vec![16.0, 17.0]);
        assert_eq!(bench.pan_samples, vec![16.0]);
        assert_eq!(bench.zoom_samples, vec![17.0]);
        assert_eq!(bench.cpu_pan, vec![4.0]);
        assert_eq!(bench.cpu_all, vec![4.0]);
    }

    #[test]
    fn raw_sample_output_is_machine_readable_and_preserves_order() {
        assert_eq!(raw_samples(&[1.25, 2.5]), "[1.2500,2.5000]");
        assert_eq!(raw_samples(&[]), "[]");
    }
}

fn arg_usize(args: &[String], name: &str, default: usize) -> usize {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn arg_string(args: &[String], name: &str, default: &str) -> String {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| default.to_string())
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let components = arg_usize(&args, "--components", 5000);
    let frames_per_phase = arg_usize(&args, "--frames-per-phase", 600);
    let warmup = arg_usize(&args, "--warmup", 60);
    let out_path = arg_string(&args, "--out", "schematic_bench.json");
    let seed = arg_usize(&args, "--seed", 0x5EED) as u64;
    let full_shell = args.iter().any(|arg| arg == "--full-shell");
    let compositor_control = args.iter().any(|arg| arg == "--compositor-control");
    let full_shell = full_shell && !compositor_control;

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_title("Neocicu schematic bench"),
        ..Default::default()
    };

    eframe::run_native(
        "schematic_bench",
        native_options,
        Box::new(move |_cc| {
            let history = (!compositor_control).then(|| representative_sheet(components, seed));
            let (history, shell) = if full_shell {
                (None, Some(Shell::for_benchmark(history)))
            } else {
                (history, None)
            };
            Ok(Box::new(Bench {
                history,
                canvas: Canvas::new(),
                shell,
                compositor_control,
                activity: VecDeque::new(),
                components,
                frames_per_phase,
                warmup,
                phase: Phase::Warmup,
                frame_in_phase: 0,
                samples: Vec::new(),
                pan_samples: Vec::new(),
                zoom_samples: Vec::new(),
                drag_samples: Vec::new(),
                cpu_pan: Vec::new(),
                cpu_zoom: Vec::new(),
                cpu_drag: Vec::new(),
                cpu_all: Vec::new(),
                cpu_shell_pan: Vec::new(),
                cpu_shell_zoom: Vec::new(),
                cpu_shell_drag: Vec::new(),
                cpu_shell_all: Vec::new(),
                ui_cpu_pan: Vec::new(),
                ui_cpu_zoom: Vec::new(),
                ui_cpu_drag: Vec::new(),
                ui_cpu_all: Vec::new(),
                last_frame: None,
                out_path,
                reported: false,
                seed,
                drag_origin: Point::ZERO,
                adapter: None,
            }))
        }),
    )
}
