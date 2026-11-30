//! Optional-style GPU compute primitives for independent simulation workloads.
//!
//! The first kernel accelerates batches of independent affine sample
//! evaluations, a useful building block for Monte-Carlo sweeps. It does not
//! assemble or solve circuit matrices: the DC and transient solvers remain CPU
//! implementations, and callers must not treat this as general circuit GPU
//! acceleration.

use std::sync::mpsc;

use thiserror::Error;
use wgpu::util::DeviceExt;

const SAMPLE_KERNEL: &str = r#"
struct Sample {
    value: f32,
    scale: f32,
    offset: f32,
    result: f32,
};

struct Samples {
    items: array<Sample>,
};

@group(0) @binding(0) var<storage, read_write> samples: Samples;

@compute @workgroup_size(64)
fn evaluate(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if (i < arrayLength(&samples.items)) {
        samples.items[i].result =
            samples.items[i].value * samples.items[i].scale + samples.items[i].offset;
    }
}
"#;

/// Samples processed per workgroup by `SAMPLE_KERNEL`.
///
/// Must match the literal `@workgroup_size(64)` in the shader source.
const WORKGROUP_SIZE: u32 = 64;

/// Name of the compute entry point in `SAMPLE_KERNEL`.
const KERNEL_ENTRY_POINT: &str = "evaluate";

/// Packed size in bytes of one `Sample` record in the storage buffer.
///
/// Four `f32`s (`value`, `scale`, `offset`, `result`), native endian, matching
/// the WGSL `Sample` struct layout (alignment 4, stride 16).
const SAMPLE_STRIDE: usize = 4 * std::mem::size_of::<f32>();

/// Byte offset of the `result` field within a packed `Sample` record.
const RESULT_FIELD_OFFSET: usize = 3 * std::mem::size_of::<f32>();

/// One independent sample passed to the GPU Monte-Carlo primitive.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AffineSample {
    pub value: f32,
    pub scale: f32,
    pub offset: f32,
}

/// Device initialization or compute failures.
#[derive(Debug, Error)]
pub enum GpuError {
    #[error("no compatible GPU compute adapter is available")]
    AdapterUnavailable,
    #[error("GPU device request failed: {0}")]
    Device(String),
    #[error("GPU result mapping failed: {0}")]
    Map(String),
}

/// Evaluate independent affine samples on a compute-capable adapter.
///
/// This is intentionally a low-level Monte-Carlo building block; it does not
/// imply that Neocicu's circuit equation assembly or solve runs on the GPU.
/// Adapter initialization is asynchronous and may fail on headless or
/// unsupported systems.
///
/// Empty input returns an empty output without requesting a GPU adapter.
pub async fn evaluate_affine_samples(samples: &[AffineSample]) -> Result<Vec<f32>, GpuError> {
    if samples.is_empty() {
        return Ok(Vec::new());
    }

    let instance = wgpu::Instance::default();
    let adapter = request_compute_adapter(&instance).await?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .map_err(|error| GpuError::Device(error.to_string()))?;

    let packed = pack_samples(samples);
    let byte_len = packed.len();
    let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("neocicu Monte-Carlo samples"),
        contents: &packed,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("neocicu affine sample kernel"),
        source: wgpu::ShaderSource::Wgsl(SAMPLE_KERNEL.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("neocicu affine sample bindings"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("neocicu affine sample bind group"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: input.as_entire_binding(),
        }],
    });
    // The input is writable storage so the kernel can update each sample in
    // place; read back its packed result field after dispatch.
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("neocicu affine sample pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("neocicu affine sample pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some(KERNEL_ENTRY_POINT),
        compilation_options: Default::default(),
        cache: None,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("neocicu Monte-Carlo readback"),
        size: byte_len as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("neocicu affine sample encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("neocicu affine sample pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(workgroup_count(samples.len()), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&input, 0, &readback, 0, byte_len as u64);
    queue.submit([encoder.finish()]);

    let slice = readback.slice(..);
    let (sender, receiver) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| GpuError::Map(error.to_string()))?;
    receiver
        .recv()
        .map_err(|error| GpuError::Map(error.to_string()))?
        .map_err(|error| GpuError::Map(error.to_string()))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|error| GpuError::Map(error.to_string()))?;
    let results = unpack_results(&mapped);
    drop(mapped);
    readback.unmap();
    Ok(results)
}

/// Request a compute adapter; `GpuError::AdapterUnavailable` when none matches.
async fn request_compute_adapter(instance: &wgpu::Instance) -> Result<wgpu::Adapter, GpuError> {
    instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|_| GpuError::AdapterUnavailable)
}

/// Number of workgroups to dispatch so `sample_count` samples are covered.
///
/// `SAMPLE_KERNEL` bounds-checks `global_invocation_id`, so the final
/// workgroup may contain idle threads; total dispatched threads are
/// `workgroup_count(n) * WORKGROUP_SIZE`, always `>= n`.
fn workgroup_count(sample_count: usize) -> u32 {
    sample_count.div_ceil(WORKGROUP_SIZE as usize) as u32
}

/// Packed byte length of `sample_count` samples.
fn packed_len(sample_count: usize) -> usize {
    sample_count * SAMPLE_STRIDE
}

/// Pack samples as four native-endian `f32`s each (`value`, `scale`, `offset`,
/// zero `result`), matching the WGSL `Sample` layout.
fn pack_samples(samples: &[AffineSample]) -> Vec<u8> {
    let mut packed = Vec::with_capacity(packed_len(samples.len()));
    for sample in samples {
        packed.extend_from_slice(&sample.value.to_ne_bytes());
        packed.extend_from_slice(&sample.scale.to_ne_bytes());
        packed.extend_from_slice(&sample.offset.to_ne_bytes());
        packed.extend_from_slice(&0.0_f32.to_ne_bytes());
    }
    packed
}

/// Extract the `result` field from each packed 16-byte `Sample`, preserving
/// order; trailing bytes that do not form a full record are ignored.
fn unpack_results(packed: &[u8]) -> Vec<f32> {
    packed
        .as_chunks::<SAMPLE_STRIDE>()
        .0
        .iter()
        .map(|sample| {
            f32::from_ne_bytes(
                sample[RESULT_FIELD_OFFSET..RESULT_FIELD_OFFSET + std::mem::size_of::<f32>()]
                    .try_into()
                    .expect("four-byte result"),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- async plumbing (no external runtime is a dependency) ---------------

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};

        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = std::pin::pin!(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    // --- CPU reference (independent of the GPU path) ------------------------

    fn affine_reference(sample: &AffineSample) -> f32 {
        sample.value * sample.scale + sample.offset
    }

    // --- workgroup planning -------------------------------------------------

    #[test]
    fn workgroup_size_is_64_matching_kernel_and_packing_invariants() {
        assert_eq!(WORKGROUP_SIZE, 64);
        // Kernel literal must match the constant used for dispatch planning.
        assert!(SAMPLE_KERNEL.contains("@workgroup_size(64)"));
        assert_eq!(SAMPLE_STRIDE, 4 * std::mem::size_of::<f32>());
        assert_eq!(SAMPLE_STRIDE, 16);
        assert_eq!(RESULT_FIELD_OFFSET, 3 * std::mem::size_of::<f32>());
        assert_eq!(RESULT_FIELD_OFFSET, 12);
        assert_eq!(
            RESULT_FIELD_OFFSET + std::mem::size_of::<f32>(),
            SAMPLE_STRIDE
        );
        assert_eq!(std::mem::size_of::<AffineSample>(), 3 * 4);
    }

    #[test]
    fn workgroup_count_covers_every_sample_exactly_once() {
        let ws = WORKGROUP_SIZE as usize;
        // Exact expected values, computed independently of `workgroup_count`.
        let table: &[(usize, u32)] = &[
            (0, 0),
            (1, 1),
            (2, 1),
            (ws - 1, 1),
            (ws, 1),
            (ws + 1, 2),
            (2 * ws - 1, 2),
            (2 * ws, 2),
            (2 * ws + 1, 3),
            (3 * ws, 3),
            (3 * ws + 1, 4),
            (1000, 16),
            (ws * 65_535, 65_535),
            (ws * 65_535 + 1, 65_536),
        ];
        for &(n, expected) in table {
            assert_eq!(workgroup_count(n), expected, "workgroup_count({n})");
        }

        // Structural invariants for a wide range of sample counts.
        for n in 0..=4 * ws {
            let count = workgroup_count(n) as usize;
            let total_threads = count * ws;
            assert_eq!(count == 0, n == 0, "n={n}");
            assert!(total_threads >= n, "n={n} count={count}");
            if count > 0 {
                assert!((count - 1) * ws < n, "n={n} count={count}");
                assert!(total_threads - n < ws, "n={n} count={count}");
            }
        }
    }

    // --- packing / unpacking ------------------------------------------------

    fn f32_at(bytes: &[u8], offset: usize) -> f32 {
        f32::from_ne_bytes(bytes[offset..offset + 4].try_into().expect("4 bytes"))
    }

    #[test]
    fn pack_samples_writes_native_endian_f32_triplets_with_zero_result() {
        let samples = [
            AffineSample {
                value: 1.5,
                scale: -2.0,
                offset: 0.25,
            },
            AffineSample {
                value: 0.0,
                scale: 3.5,
                offset: -7.25,
            },
            AffineSample {
                value: f32::MAX,
                scale: 1.0,
                offset: -1.0,
            },
            AffineSample {
                value: -0.0,
                scale: 0.0,
                offset: 42.0,
            },
        ];

        let packed = pack_samples(&samples);
        assert_eq!(packed.len(), samples.len() * SAMPLE_STRIDE);
        assert_eq!(packed.len(), packed_len(samples.len()));

        for (i, sample) in samples.iter().enumerate() {
            let base = i * SAMPLE_STRIDE;
            // Field order and values, independently read back from raw bytes.
            assert_eq!(f32_at(&packed, base).to_bits(), sample.value.to_bits());
            assert_eq!(f32_at(&packed, base + 4).to_bits(), sample.scale.to_bits());
            assert_eq!(f32_at(&packed, base + 8).to_bits(), sample.offset.to_bits());
            // The `result` slot starts at zero; the kernel overwrites it.
            assert_eq!(f32_at(&packed, base + RESULT_FIELD_OFFSET).to_bits(), 0);
            assert_eq!(
                &packed[base + RESULT_FIELD_OFFSET..base + SAMPLE_STRIDE],
                &[0; 4]
            );
        }

        assert!(pack_samples(&[]).is_empty());
        assert_eq!(packed_len(0), 0);
        assert_eq!(packed_len(3), 3 * SAMPLE_STRIDE);
    }

    #[test]
    fn unpack_results_reads_only_result_field_in_order_and_drops_trailing_bytes() {
        // Hand-built buffer (not produced by `pack_samples`) with distractor
        // values in the value/scale/offset fields and known `result` payloads.
        let results = [3.25_f32, -0.0, 1e9, -42.5, 0.0, f32::MIN, f32::INFINITY];
        let mut packed = Vec::new();
        for (i, &result) in results.iter().enumerate() {
            packed.extend_from_slice(&f32::NAN.to_ne_bytes()); // distractor value
            packed.extend_from_slice(&(i as f32).to_ne_bytes()); // distractor scale
            packed.extend_from_slice(&(-1.0_f32).to_ne_bytes()); // distractor offset
            packed.extend_from_slice(&result.to_ne_bytes());
        }
        // Trailing bytes that cannot form a full 16-byte record are ignored.
        packed.extend_from_slice(&[0xAB; SAMPLE_STRIDE - 1]);

        let got = unpack_results(&packed);
        assert_eq!(got.len(), results.len());
        for (got, expected) in got.iter().zip(results.iter()) {
            assert_eq!(got.to_bits(), expected.to_bits());
        }
        // In particular order is preserved and NaN distractors do not leak.
        assert_eq!(got[0], 3.25);
        assert!(got[6].is_infinite() && got[6].is_sign_positive());

        assert!(unpack_results(&[]).is_empty());
        assert!(unpack_results(&[0xFF; SAMPLE_STRIDE - 1]).is_empty());
    }

    #[test]
    fn pack_then_unpack_yields_zero_results_until_kernel_writes_them() {
        let samples = [
            AffineSample {
                value: 5.0,
                scale: 5.0,
                offset: 5.0,
            },
            AffineSample {
                value: -3.0,
                scale: 2.0,
                offset: 9.0,
            },
        ];
        let packed = pack_samples(&samples);
        // Packed input has zero `result`; unpacking it reads back zeros, not
        // the (uncomputed) affine outputs. `affine_reference` is NOT consulted.
        let got = unpack_results(&packed);
        assert_eq!(got, vec![0.0; samples.len()]);
        // But the same buffer's input fields still carry the original samples,
        // which is what the kernel reads to compute `result`.
        for (i, sample) in samples.iter().enumerate() {
            let base = i * SAMPLE_STRIDE;
            let recovered = AffineSample {
                value: f32_at(&packed, base),
                scale: f32_at(&packed, base + 4),
                offset: f32_at(&packed, base + 8),
            };
            assert_eq!(&recovered, sample);
            // Sanity: reference is a real, non-identity computation.
            assert_ne!(affine_reference(sample), got[i]);
        }
    }

    // --- kernel source validation (no GPU required) -------------------------

    fn parsed_kernel() -> wgpu::naga::Module {
        wgpu::naga::front::wgsl::parse_str(SAMPLE_KERNEL).expect("kernel must parse as WGSL")
    }

    #[test]
    fn kernel_is_valid_wgsl_and_passes_naga_validation() {
        let module = parsed_kernel();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("kernel must pass naga validation");
    }

    #[test]
    fn kernel_entry_point_is_compute_named_evaluate_with_64_workgroup() {
        let module = parsed_kernel();
        let entry = module
            .entry_points
            .iter()
            .find(|e| e.name == KERNEL_ENTRY_POINT)
            .expect("entry point `evaluate` must exist");
        assert!(matches!(&entry.stage, wgpu::naga::ShaderStage::Compute));
        assert_eq!(entry.workgroup_size, [WORKGROUP_SIZE, 1, 1]);
        // The pipeline is created with exactly this entry point name.
        // (construction in `evaluate_affine_samples` uses KERNEL_ENTRY_POINT).
    }

    #[test]
    fn kernel_sample_layout_matches_host_packing() {
        let module = parsed_kernel();
        let sample_ty = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("Sample"))
            .map(|(_, ty)| &ty.inner)
            .expect("WGSL struct `Sample` must exist");

        let wgpu::naga::TypeInner::Struct { members, span } = sample_ty else {
            panic!("`Sample` must be a struct, got {sample_ty:?}");
        };
        assert_eq!(*span as usize, SAMPLE_STRIDE);

        let expected = [
            ("value", 0_usize),
            ("scale", 4),
            ("offset", 8),
            ("result", RESULT_FIELD_OFFSET),
        ];
        assert_eq!(members.len(), expected.len());
        for (member, (name, offset)) in members.iter().zip(expected.iter()) {
            assert_eq!(member.name.as_deref(), Some(*name));
            assert_eq!(member.offset as usize, *offset, "field `{name}`");
            assert!(matches!(
                &module.types[member.ty].inner,
                wgpu::naga::TypeInner::Scalar(wgpu::naga::Scalar {
                    kind: wgpu::naga::ScalarKind::Float,
                    width: 4,
                })
            ));
        }
    }

    #[test]
    fn kernel_binds_single_read_write_storage_buffer_at_group0_binding0() {
        let module = parsed_kernel();
        let globals: Vec<_> = module.global_variables.iter().collect();
        assert_eq!(globals.len(), 1, "exactly one global binding");
        let (_, global) = globals[0];
        assert_eq!(global.name.as_deref(), Some("samples"));
        let binding = global.binding.expect("must have a resource binding");
        assert_eq!(binding.group, 0);
        assert_eq!(binding.binding, 0);
        let naga_read_write = wgpu::naga::StorageAccess::LOAD | wgpu::naga::StorageAccess::STORE;
        assert!(
            matches!(
                &global.space,
                wgpu::naga::AddressSpace::Storage { access } if *access == naga_read_write
            ),
            "expected read_write storage, got {:?}",
            global.space
        );
    }

    #[test]
    fn kernel_bounds_checks_invocation_and_computes_affine_result() {
        // Regression guards on the exact arithmetic the kernel performs;
        // determinism is checked end-to-end in the GPU test below.
        assert!(SAMPLE_KERNEL.contains("@builtin(global_invocation_id)"));
        assert!(SAMPLE_KERNEL.contains("if (i < arrayLength(&samples.items))"));
        assert!(SAMPLE_KERNEL
            .contains("samples.items[i].value * samples.items[i].scale + samples.items[i].offset"));
        assert!(SAMPLE_KERNEL.contains("samples.items[i].result ="));
        assert!(SAMPLE_KERNEL.contains("@group(0) @binding(0) var<storage, read_write>"));
    }

    // --- error reporting ----------------------------------------------------

    #[test]
    fn gpu_error_display_messages_are_stable() {
        assert_eq!(
            GpuError::AdapterUnavailable.to_string(),
            "no compatible GPU compute adapter is available"
        );
        assert_eq!(
            GpuError::Device("boom".to_string()).to_string(),
            "GPU device request failed: boom"
        );
        assert_eq!(
            GpuError::Map("kaput".to_string()).to_string(),
            "GPU result mapping failed: kaput"
        );
        // Usable as a std error.
        let _: &dyn std::error::Error = &GpuError::AdapterUnavailable;
    }

    #[test]
    fn adapter_request_failure_maps_to_adapter_unavailable() {
        // An instance with no backends can never produce an adapter; the
        // error path must surface `GpuError::AdapterUnavailable`, not panic.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::empty(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let result = block_on(request_compute_adapter(&instance));
        assert!(matches!(result, Err(GpuError::AdapterUnavailable)));
    }

    // --- empty-input fallback ----------------------------------------------

    #[test]
    fn empty_input_returns_empty_output_without_touching_gpu() {
        // Empty input short-circuits before adapter/device creation, so this
        // holds even on machines with no GPU at all.
        let result = block_on(evaluate_affine_samples(&[])).expect("empty input must not fail");
        assert!(result.is_empty());
    }

    // --- GPU end-to-end deterministic semantics (when an adapter exists) ---

    /// Samples whose affine results are exactly representable in `f32`, plus a
    /// batch larger than one 64-thread workgroup (199 = 3*64 + 7) to exercise
    /// multi-workgroup dispatch and the kernel's out-of-bounds guard.
    fn known_samples() -> Vec<AffineSample> {
        let mut samples: Vec<AffineSample> = (0..199)
            .map(|i| AffineSample {
                value: i as f32,
                scale: 2.0,
                offset: 1.0,
            })
            .collect();
        samples.extend_from_slice(&[
            AffineSample {
                value: -3.5,
                scale: -2.0,
                offset: 0.25,
            },
            AffineSample {
                value: 0.0,
                scale: 123.0,
                offset: -4.5,
            },
            AffineSample {
                value: 7.25,
                scale: 0.0,
                offset: 8.5,
            },
        ]);
        samples
    }

    fn assert_matches_cpu_reference(samples: &[AffineSample], actual: &[f32], ctx: &str) {
        assert_eq!(actual.len(), samples.len(), "{ctx}: output length");
        for (i, (sample, &got)) in samples.iter().zip(actual.iter()).enumerate() {
            let want = affine_reference(sample);
            // Chosen inputs make `value*scale+offset` exact in f32; allow a
            // tiny tolerance for backend FMA contraction.
            let tol = 1e-4_f32.max(want.abs() * 1e-6);
            assert!(
                (got - want).abs() <= tol,
                "{ctx}: sample {i} ({sample:?}): got {got}, want {want}"
            );
        }
    }

    #[test]
    fn gpu_kernel_matches_cpu_reference_when_adapter_available() {
        let samples = known_samples();
        match block_on(evaluate_affine_samples(&samples)) {
            Ok(actual) => assert_matches_cpu_reference(&samples, &actual, "gpu"),
            // No compute adapter in this environment: nothing GPU-side to check.
            Err(GpuError::AdapterUnavailable) => {}
            Err(error) => panic!("GPU evaluation failed on an available adapter: {error}"),
        }
    }

    #[test]
    fn gpu_kernel_is_deterministic_when_adapter_available() {
        let samples = known_samples();
        let first = block_on(evaluate_affine_samples(&samples));
        let second = block_on(evaluate_affine_samples(&samples));
        match (first, second) {
            (Ok(a), Ok(b)) => {
                assert_matches_cpu_reference(&samples, &a, "run 1");
                assert_matches_cpu_reference(&samples, &b, "run 2");
                // Bit-for-bit identical across runs: no randomness, no
                // ordering nondeterminism in this kernel.
                assert_eq!(a, b);
            }
            // No adapter: nothing GPU-side to check.
            (Err(GpuError::AdapterUnavailable), Err(GpuError::AdapterUnavailable)) => {}
            (first, second) => {
                panic!("GPU evaluation failed on an available adapter: {first:?} / {second:?}")
            }
        }
    }
}
