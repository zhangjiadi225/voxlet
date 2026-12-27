//! Persistent particles own their own ping-pong storage. The host uploads spawn
//! requests only. Live counts stay on the device through the indirect draw.
use crate::pipelines::create_emitter_pipelines;
use bytemuck::{Pod, Zeroable};
use voxlet_sim::{ParticleParams, SimFrameSnapshot};
use wgpu::{util::DeviceExt, Buffer, BufferUsages as Usage, Device, Queue};

pub(super) const CAPACITY: u32 = 16_384;
const WORKGROUP: u32 = 128;
const _: () = assert!(CAPACITY == WORKGROUP * WORKGROUP);
// DrawIndirectArgs, survivor count, block offsets and one live bit per slot.
const INDEX_WORDS: usize = (5 + CAPACITY / WORKGROUP + CAPACITY / 32) as usize;
const RESET: [u32; INDEX_WORDS] = {
    let mut words = [0; INDEX_WORDS];
    words[0] = 4;
    words
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SpawnBatch {
    origin_speed: [f32; 4],
    spread_life_gravity_size: [f32; 4],
    emissive_drag_bounce: [f32; 4],
    colors_end_index: [u32; 4],
}

pub(super) struct Emitter {
    index: wgpu::ComputePipeline,
    index_groups: [wgpu::BindGroup; 2],
    compute: wgpu::ComputePipeline,
    render: wgpu::RenderPipeline,
    state: [Buffer; 2],
    indirect: [Buffer; 2],
    params: Buffer,
    requests: Buffer,
    compute_groups: [wgpu::BindGroup; 2],
    render_groups: [wgpu::BindGroup; 2],
    current: usize,
    seed: u32,
    spawns: SpawnQueue,
}

#[derive(Default)]
struct SpawnQueue {
    last_frame: Option<u64>,
    fraction: f32,
    batches: Vec<SpawnBatch>,
    // Upper bound used to retire idle resources without a synchronous GPU readback.
    remaining_sec: f32,
}

fn binding(binding: u32, buffer: &Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn request_buffer(device: &Device, count: usize) -> Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("particle-batches"),
        size: (count * std::mem::size_of::<SpawnBatch>()) as u64,
        usage: Usage::STORAGE | Usage::COPY_DST,
        mapped_at_creation: false,
    })
}

fn compute_groups(
    device: &Device,
    pipeline: &wgpu::ComputePipeline,
    camera: &Buffer,
    state: &[Buffer; 2],
    indirect: &[Buffer; 2],
    params: &Buffer,
    requests: &Buffer,
) -> [wgpu::BindGroup; 2] {
    let layout = pipeline.get_bind_group_layout(0);
    std::array::from_fn(|read| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle-step-bindings"),
            layout: &layout,
            entries: &[
                binding(0, camera),
                binding(4, &state[read]),
                binding(5, &indirect[read]),
                binding(6, &state[1 - read]),
                binding(7, &indirect[1 - read]),
                binding(8, params),
                binding(9, requests),
            ],
        })
    })
}

impl Emitter {
    pub fn new(device: &Device, camera: &Buffer) -> Self {
        let (index, compute, render) = create_emitter_pipelines(device);
        let readback = if cfg!(test) {
            Usage::COPY_SRC
        } else {
            Usage::empty()
        };
        let state = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle-state"),
                size: 64 * u64::from(CAPACITY),
                usage: Usage::STORAGE | readback,
                mapped_at_creation: false,
            })
        });
        let indirect = std::array::from_fn(|_| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("particle-indirect"),
                contents: bytemuck::cast_slice(&RESET),
                usage: Usage::STORAGE | Usage::INDIRECT | Usage::COPY_DST | readback,
            })
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-step-params"),
            size: 16,
            usage: Usage::UNIFORM | Usage::COPY_DST,
            mapped_at_creation: false,
        });
        let requests = request_buffer(device, 1);
        let layout = index.get_bind_group_layout(0);
        let index_groups = std::array::from_fn(|read| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particle-index-bindings"),
                layout: &layout,
                entries: &[
                    binding(4, &state[read]),
                    binding(5, &indirect[read]),
                    binding(7, &indirect[1 - read]),
                    binding(8, &params),
                ],
            })
        });
        let compute_groups = compute_groups(
            device, &compute, camera, &state, &indirect, &params, &requests,
        );
        let layout = render.get_bind_group_layout(0);
        let render_groups = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particle-render-bindings"),
                layout: &layout,
                entries: &[binding(0, camera), binding(4, &state[i])],
            })
        });
        Self {
            index,
            index_groups,
            compute,
            render,
            state,
            indirect,
            params,
            requests,
            compute_groups,
            render_groups,
            current: 0,
            seed: 1,
            spawns: SpawnQueue::default(),
        }
    }

    pub fn idle(&self) -> bool {
        self.spawns.remaining_sec <= 0.0
    }

    pub fn step(
        &mut self,
        device: &Device,
        queue: &Queue,
        camera: &Buffer,
        encoder: &mut wgpu::CommandEncoder,
        snapshot: &SimFrameSnapshot,
    ) {
        let Some(dt) = self.spawns.prepare(snapshot) else {
            return;
        };
        let count = self.spawns.spawn_count();
        if count == 0 && dt == 0. {
            return;
        }
        let batches = bytemuck::cast_slice(&self.spawns.batches);
        if batches.len() as u64 > self.requests.size() {
            self.requests = request_buffer(device, self.spawns.batches.len().next_power_of_two());
            self.compute_groups = compute_groups(
                device,
                &self.compute,
                camera,
                &self.state,
                &self.indirect,
                &self.params,
                &self.requests,
            );
        }
        if !batches.is_empty() {
            queue.write_buffer(&self.requests, 0, batches);
        }
        let params = [
            dt.to_bits(),
            count,
            self.spawns.batches.len() as u32,
            self.seed,
        ];
        self.seed = self.seed.wrapping_add(count * 2);
        queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&params));
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("voxlet-particle-step"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.index);
        pass.set_bind_group(0, &self.index_groups[self.current], &[]);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&self.compute);
        pass.set_bind_group(0, &self.compute_groups[self.current], &[]);
        pass.dispatch_workgroups(CAPACITY / WORKGROUP, 1, 1);
        self.current = 1 - self.current;
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.render);
        pass.set_bind_group(0, &self.render_groups[self.current], &[]);
        pass.draw_indirect(&self.indirect[self.current], 0);
    }
}

impl SpawnQueue {
    fn enqueue(&mut self, count: u32, p: ParticleParams) {
        let start = self.spawn_count();
        if count == 0 || start == CAPACITY || p.lifetime_sec <= 0. {
            return;
        }
        let end = start.saturating_add(count).min(CAPACITY);
        self.remaining_sec = self.remaining_sec.max(p.lifetime_sec);
        let [x, y, z] = p.origin;
        self.batches.push(SpawnBatch {
            origin_speed: [x, y, z, p.speed],
            spread_life_gravity_size: [
                p.spread.clamp(0., std::f32::consts::PI),
                p.lifetime_sec,
                p.gravity,
                p.size.max(0.),
            ],
            emissive_drag_bounce: [
                p.emissive.max(0.),
                p.drag.max(0.),
                p.bounce.clamp(0., 1.),
                0.,
            ],
            colors_end_index: [
                u32::from_le_bytes(p.color_rgba),
                u32::from_le_bytes(p.end_color_rgba),
                end,
                0,
            ],
        });
    }

    fn spawn_count(&self) -> u32 {
        self.batches.last().map_or(0, |b| b.colors_end_index[2])
    }

    fn prepare(&mut self, snapshot: &SimFrameSnapshot) -> Option<f32> {
        if self.last_frame == Some(snapshot.frame_id) {
            return None;
        }
        self.last_frame = Some(snapshot.frame_id);
        let dt = snapshot.dt_sec.max(0.);
        self.remaining_sec = (self.remaining_sec - dt).max(0.);
        self.batches.clear();
        for burst in &snapshot.particle_bursts {
            self.enqueue(burst.count, burst.params);
        }
        if let Some(emitter) = snapshot.particle_emitter {
            let amount = (self.fraction + emitter.rate.max(0.) * dt).min(CAPACITY as f32);
            self.fraction = amount.fract();
            self.enqueue(amount as u32, emitter.params);
        } else {
            self.fraction = 0.;
        }
        Some(dt)
    }
}

/// Submit the same simulation update with or without a render target.
pub(super) fn encode_step(
    slot: &mut Option<Box<Emitter>>,
    device: &Device,
    queue: &Queue,
    camera: &Buffer,
    encoder: &mut wgpu::CommandEncoder,
    snapshot: &SimFrameSnapshot,
) {
    if snapshot.particle_emitter.is_some() || !snapshot.particle_bursts.is_empty() {
        slot.get_or_insert_with(|| Box::new(Emitter::new(device, camera)));
    } else if slot.as_ref().is_some_and(|p| p.idle()) {
        *slot = None;
    }
    if let Some(particles) = slot {
        particles.step(device, queue, camera, encoder, snapshot);
    }
}

impl crate::VoxletGpuRenderer {
    /// A skipped presentation still owns a scaled interval of simulation time.
    /// Advance existing particles before appending this frame's births. Reusing
    /// the same frame ID is harmless, including a later render of this sample.
    pub fn advance_unpresented_particles(
        &mut self,
        bundle: &voxlet_format::VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        [width, height]: [u32; 2],
    ) {
        if self.persistent.is_none()
            && snapshot.particle_emitter.is_none()
            && snapshot.particle_bursts.is_empty()
        {
            return;
        }
        // Compute reads the same ground height and wind as a submitted frame.
        let scale = snapshot
            .pixel_upscale_override
            .unwrap_or(self.pixel_upscale);
        let (vw, vh) = Self::view_size(scale, width, height);
        let camera = crate::compute_camera_frustum(bundle, snapshot, vw, vh, self.light_count);
        self.queue
            .write_buffer(&self.cam_ubuf, 0, bytemuck::bytes_of(&camera.uniform));
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-particle-only-frame"),
            });
        encode_step(
            &mut self.persistent,
            &self.device,
            &self.queue,
            &self.cam_ubuf,
            &mut encoder,
            snapshot,
        );
        self.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests;
