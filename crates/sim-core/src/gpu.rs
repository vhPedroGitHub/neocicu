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
pub async fn evaluate_affine_samples(samples: &[AffineSample]) -> Result<Vec<f32>, GpuError> {
    if samples.is_empty() {
        return Ok(Vec::new());
    }

    let instance = wgpu::Instance::default();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
        })
        .await
        .map_err(|_| GpuError::AdapterUnavailable)?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .map_err(|error| GpuError::Device(error.to_string()))?;

    let mut packed = Vec::with_capacity(samples.len() * 16);
    for sample in samples {
        packed.extend_from_slice(&sample.value.to_ne_bytes());
        packed.extend_from_slice(&sample.scale.to_ne_bytes());
        packed.extend_from_slice(&sample.offset.to_ne_bytes());
        packed.extend_from_slice(&0.0_f32.to_ne_bytes());
    }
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
        push_constant_ranges: &[],
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("neocicu affine sample pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("evaluate"),
        compilation_options: Default::default(),
        cache: None,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("neocicu Monte-Carlo readback"),
        size: (samples.len() * 16) as u64,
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
        pass.dispatch_workgroups(samples.len().div_ceil(64) as u32, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&input, 0, &readback, 0, (samples.len() * 16) as u64);
    queue.submit([encoder.finish()]);

    let slice = readback.slice(..);
    let (sender, receiver) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait)
        .map_err(|error| GpuError::Map(error.to_string()))?;
    receiver
        .recv()
        .map_err(|error| GpuError::Map(error.to_string()))?
        .map_err(|error| GpuError::Map(error.to_string()))?;

    let mapped = slice.get_mapped_range();
    let results = mapped
        .chunks_exact(16)
        .map(|sample| f32::from_ne_bytes(sample[12..16].try_into().expect("four-byte result")))
        .collect();
    drop(mapped);
    readback.unmap();
    Ok(results)
}
