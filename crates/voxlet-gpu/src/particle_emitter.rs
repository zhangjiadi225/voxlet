//! Persistent particles own their own ping-pong storage. The host uploads spawn
//! requests only. Live counts stay on the device through the indirect draw.
use crate::pipelines::create_emitter_pipelines;
use bytemuck::{Pod, Zeroable};
use voxlet_sim::{ParticleParams, SimFrameSnapshot};
use wgpu::{util::DeviceExt, Buffer, BufferUsages as Usage, Device, Queue};

pub(super) const CAPACITY: u32 = 16_384;
const WORKGROUP: u32 = 128;
const MAX_GROUPS: u32 = CAPACITY / WORKGROUP;
const INITIAL_CAPACITY: u32 = WORKGROUP * 2;
// DrawIndirectArgs (4) + survivor count (1).
const INDEX_HEADER_WORDS: usize = 5;
const INDEX_HEADER_BYTES: u64 = (INDEX_HEADER_WORDS * std::mem::size_of::<u32>()) as u64;
const PARTICLE_BYTES: u64 = 64;
const MAX_ACTIVE_WAVES: usize = 256;
const _: () = assert!(CAPACITY == WORKGROUP * WORKGROUP);
const _: () = assert!(MAX_GROUPS == WORKGROUP);
const _: () = assert!(INITIAL_CAPACITY == WORKGROUP * 2);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ParticleStepParams {
    dt: f32,
    spawn_count: u32,
    batch_count: u32,
    seed: u32,
    capacity: u32,
    max_live: u32,
    _pad: [u32; 2],
}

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
    capacity: u32,
    current: usize,
    seed: u32,
    spawns: SpawnQueue,
    #[cfg(test)]
    last_dispatch_groups: u32,
}

#[derive(Clone, Copy)]
struct ActiveWave {
    count: u32,
    age_sec: f32,
    lifetime_sec: f32,
}

struct SpawnQueue {
    last_frame: Option<u64>,
    fraction: f32,
    batches: Vec<SpawnBatch>,
    // Conservative per-wave age upper bounds avoid synchronous GPU readbacks.
    waves: Vec<ActiveWave>,
    live_bound: u32,
    remaining_sec: f32,
    max_capacity: u32,
}

impl Default for SpawnQueue {
    fn default() -> Self {
        Self::new(CAPACITY)
    }
}

fn max_allocated(max_capacity: u32) -> u32 {
    max_capacity
        .clamp(1, CAPACITY)
        .next_multiple_of(WORKGROUP)
        .min(CAPACITY)
}

fn min_allocated(max_capacity: u32) -> u32 {
    INITIAL_CAPACITY.min(max_allocated(max_capacity))
}

fn capacity_for(needed: u32, min_capacity: u32, max_alloc: u32) -> u32 {
    if needed <= min_capacity {
        min_capacity
    } else {
        needed
            .min(max_alloc)
            .checked_next_power_of_two()
            .unwrap_or(max_alloc)
            .min(max_alloc)
            .next_multiple_of(WORKGROUP)
            .min(max_alloc)
    }
}

fn indirect_words(capacity: u32) -> usize {
    INDEX_HEADER_WORDS + (capacity / WORKGROUP) as usize + (capacity / 32) as usize
}

fn dispatch_workgroups(prev_live_bound: u32, spawn_count: u32, capacity: u32) -> u32 {
    prev_live_bound
        .max(spawn_count)
        .min(capacity)
        .div_ceil(WORKGROUP)
        .min(MAX_GROUPS)
}

fn binding(binding: u32, buffer: &Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn state_buffers(device: &Device, capacity: u32) -> [Buffer; 2] {
    std::array::from_fn(|_| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-state"),
            size: PARTICLE_BYTES * u64::from(capacity),
            usage: Usage::STORAGE | Usage::COPY_SRC | Usage::COPY_DST,
            mapped_at_creation: false,
        })
    })
}

fn indirect_buffers(device: &Device, capacity: u32) -> [Buffer; 2] {
    let mut init = vec![0u32; indirect_words(capacity)];
    init[0] = 4;
    let contents = bytemuck::cast_slice(&init);
    std::array::from_fn(|_| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("particle-indirect"),
            contents,
            usage: Usage::STORAGE | Usage::INDIRECT | Usage::COPY_SRC | Usage::COPY_DST,
        })
    })
}

fn request_buffer(device: &Device, count: usize) -> Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("particle-batches"),
        size: (count * std::mem::size_of::<SpawnBatch>()) as u64,
        usage: Usage::STORAGE | Usage::COPY_DST,
        mapped_at_creation: false,
    })
}

fn index_groups(
    device: &Device,
    pipeline: &wgpu::ComputePipeline,
    state: &[Buffer; 2],
    indirect: &[Buffer; 2],
    params: &Buffer,
) -> [wgpu::BindGroup; 2] {
    let layout = pipeline.get_bind_group_layout(0);
    std::array::from_fn(|read| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle-index-bindings"),
            layout: &layout,
            entries: &[
                binding(4, &state[read]),
                binding(5, &indirect[read]),
                binding(7, &indirect[1 - read]),
                binding(8, params),
            ],
        })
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

fn render_groups(
    device: &Device,
    pipeline: &wgpu::RenderPipeline,
    camera: &Buffer,
    state: &[Buffer; 2],
) -> [wgpu::BindGroup; 2] {
    let layout = pipeline.get_bind_group_layout(0);
    std::array::from_fn(|i| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle-render-bindings"),
            layout: &layout,
            entries: &[binding(0, camera), binding(4, &state[i])],
        })
    })
}

impl Emitter {
    pub fn new(device: &Device, camera: &Buffer) -> Self {
        Self::with_capacity(device, camera, 0, CAPACITY)
    }

    pub(super) fn with_capacity(
        device: &Device,
        camera: &Buffer,
        initial_live: u32,
        max_capacity: u32,
    ) -> Self {
        let cap = max_capacity.clamp(1, CAPACITY);
        let capacity = capacity_for(initial_live, min_allocated(cap), max_allocated(cap));
        let (index, compute, render) = create_emitter_pipelines(device);
        let state = state_buffers(device, capacity);
        let indirect = indirect_buffers(device, capacity);
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-step-params"),
            size: std::mem::size_of::<ParticleStepParams>() as u64,
            usage: Usage::UNIFORM | Usage::COPY_DST,
            mapped_at_creation: false,
        });
        let requests = request_buffer(device, 1);
        let index_groups = index_groups(device, &index, &state, &indirect, &params);
        let compute_groups = compute_groups(
            device, &compute, camera, &state, &indirect, &params, &requests,
        );
        let render_groups = render_groups(device, &render, camera, &state);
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
            capacity,
            current: 0,
            seed: 1,
            spawns: SpawnQueue::new(cap),
            #[cfg(test)]
            last_dispatch_groups: 0,
        }
    }

    pub(super) fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn idle(&self) -> bool {
        self.spawns.idle()
    }

    fn reallocate(
        &mut self,
        device: &Device,
        camera: &Buffer,
        encoder: &mut wgpu::CommandEncoder,
        new_capacity: u32,
        copy_slots: u32,
    ) {
        let new_state = state_buffers(device, new_capacity);
        let new_indirect = indirect_buffers(device, new_capacity);
        let slots_to_copy = copy_slots.min(self.capacity).min(new_capacity);
        if slots_to_copy > 0 {
            let cur = self.current;
            encoder.copy_buffer_to_buffer(
                &self.state[cur],
                0,
                &new_state[cur],
                0,
                PARTICLE_BYTES * u64::from(slots_to_copy),
            );
            encoder.copy_buffer_to_buffer(
                &self.indirect[cur],
                0,
                &new_indirect[cur],
                0,
                INDEX_HEADER_BYTES,
            );
        }
        self.state = new_state;
        self.indirect = new_indirect;
        self.capacity = new_capacity;
        self.index_groups = index_groups(
            device,
            &self.index,
            &self.state,
            &self.indirect,
            &self.params,
        );
        self.compute_groups = compute_groups(
            device,
            &self.compute,
            camera,
            &self.state,
            &self.indirect,
            &self.params,
            &self.requests,
        );
        self.render_groups = render_groups(device, &self.render, camera, &self.state);
    }

    pub fn step(
        &mut self,
        device: &Device,
        queue: &Queue,
        camera: &Buffer,
        encoder: &mut wgpu::CommandEncoder,
        snapshot: &SimFrameSnapshot,
    ) {
        let prev_live_bound = self.spawns.live_bound;
        let Some(dt) = self.spawns.prepare(snapshot) else {
            return;
        };
        let count = self.spawns.spawn_count();
        if count == 0 && dt == 0. {
            return;
        }
        let max_cap = self.spawns.max_capacity;
        let min_cap = min_allocated(max_cap);
        if prev_live_bound == 0 && count == 0 {
            if self.capacity() > min_cap {
                if self.requests.size() > std::mem::size_of::<SpawnBatch>() as u64 {
                    self.requests = request_buffer(device, 1);
                }
                self.reallocate(device, camera, encoder, min_cap, 0);
            }
            #[cfg(test)]
            {
                self.last_dispatch_groups = 0;
            }
            return;
        }
        let mut requests_resized = false;
        if std::mem::size_of_val(self.spawns.batches.as_slice()) as u64 > self.requests.size() {
            self.requests = request_buffer(device, self.spawns.batches.len().next_power_of_two());
            requests_resized = true;
        }
        let needed_live = self.spawns.live_bound.max(prev_live_bound);
        let target_capacity = capacity_for(needed_live, min_cap, max_allocated(max_cap));
        if target_capacity > self.capacity() {
            self.reallocate(device, camera, encoder, target_capacity, prev_live_bound);
        } else if requests_resized {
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
        if !self.spawns.batches.is_empty() {
            queue.write_buffer(
                &self.requests,
                0,
                bytemuck::cast_slice(&self.spawns.batches),
            );
        }
        let capacity = self.capacity();
        let params = ParticleStepParams {
            dt,
            spawn_count: count,
            batch_count: self.spawns.batches.len() as u32,
            seed: self.seed,
            capacity,
            max_live: max_cap.min(capacity),
            _pad: [0; 2],
        };
        self.seed = self.seed.wrapping_add(count.wrapping_mul(2));
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let dispatch_groups = dispatch_workgroups(prev_live_bound, count, capacity);
        #[cfg(test)]
        {
            self.last_dispatch_groups = dispatch_groups;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("voxlet-particle-step"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.index);
        pass.set_bind_group(0, &self.index_groups[self.current], &[]);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&self.compute);
        pass.set_bind_group(0, &self.compute_groups[self.current], &[]);
        pass.dispatch_workgroups(dispatch_groups, 1, 1);
        self.current = 1 - self.current;
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.render);
        pass.set_bind_group(0, &self.render_groups[self.current], &[]);
        pass.draw_indirect(&self.indirect[self.current], 0);
    }
}

impl SpawnQueue {
    fn new(max_capacity: u32) -> Self {
        Self {
            last_frame: None,
            fraction: 0.0,
            batches: Vec::new(),
            waves: Vec::new(),
            live_bound: 0,
            remaining_sec: 0.0,
            max_capacity: max_capacity.clamp(1, CAPACITY),
        }
    }

    fn idle(&self) -> bool {
        self.waves.is_empty() && self.remaining_sec <= 0.0
    }

    fn enqueue(&mut self, count: u32, p: ParticleParams) {
        let start = self.spawn_count();
        if count == 0
            || start == self.max_capacity
            || !p.lifetime_sec.is_finite()
            || p.lifetime_sec <= 0.
        {
            return;
        }
        let end = start.saturating_add(count).min(self.max_capacity);
        let accepted = end - start;
        if let Some(last) = self
            .waves
            .last_mut()
            .filter(|w| w.age_sec == 0.0 && w.lifetime_sec.to_bits() == p.lifetime_sec.to_bits())
        {
            last.count = last.count.saturating_add(accepted).min(self.max_capacity);
        } else {
            self.waves.push(ActiveWave {
                count: accepted,
                age_sec: 0.0,
                lifetime_sec: p.lifetime_sec,
            });
        }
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

    fn coalesce_waves(&mut self) {
        if self.waves.len() <= MAX_ACTIVE_WAVES {
            return;
        }
        self.waves.sort_by(|a, b| {
            a.lifetime_sec
                .total_cmp(&b.lifetime_sec)
                .then_with(|| b.age_sec.total_cmp(&a.age_sec))
        });
        let mut merged = Vec::with_capacity(self.waves.len().div_ceil(2));
        for pair in self.waves.chunks(2) {
            let wave = if pair.len() == 2 {
                let [a, b] = [pair[0], pair[1]];
                ActiveWave {
                    count: a.count.saturating_add(b.count).min(self.max_capacity),
                    age_sec: a.age_sec.min(b.age_sec),
                    lifetime_sec: a.lifetime_sec.max(b.lifetime_sec),
                }
            } else {
                pair[0]
            };
            merged.push(wave);
        }
        self.waves = merged;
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
        if dt > 0.0 {
            self.waves.retain_mut(|wave| {
                let next_age = wave.age_sec + dt;
                if next_age < wave.lifetime_sec {
                    wave.age_sec = next_age;
                    true
                } else {
                    false
                }
            });
        }
        self.batches.clear();
        for burst in &snapshot.particle_bursts {
            self.enqueue(burst.count, burst.params);
        }
        if let Some(emitter) = snapshot.particle_emitter {
            let amount = (self.fraction + emitter.rate.max(0.) * dt).min(self.max_capacity as f32);
            self.fraction = amount.fract();
            self.enqueue(amount as u32, emitter.params);
        } else {
            self.fraction = 0.;
        }
        self.coalesce_waves();
        self.remaining_sec = self.waves.iter().fold(0.0f32, |acc, w| {
            acc.max((w.lifetime_sec - w.age_sec).max(0.0))
        });
        self.live_bound = self
            .waves
            .iter()
            .fold(0u32, |acc, w| acc.saturating_add(w.count))
            .min(self.max_capacity);
        Some(dt)
    }
}

fn initial_spawn_estimate(snapshot: &SimFrameSnapshot, max_capacity: u32) -> u32 {
    let mut total = 0u32;
    for burst in &snapshot.particle_bursts {
        if burst.params.lifetime_sec > 0.0 {
            total = total.saturating_add(burst.count).min(max_capacity);
        }
    }
    if let Some(emitter) = snapshot
        .particle_emitter
        .filter(|e| e.params.lifetime_sec > 0.0)
    {
        let dt = snapshot.dt_sec.max(0.0);
        let amount = (emitter.rate.max(0.0) * dt).min(max_capacity as f32);
        total = total.saturating_add(amount as u32).min(max_capacity);
    }
    total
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
        slot.get_or_insert_with(|| {
            let needed = initial_spawn_estimate(snapshot, CAPACITY);
            if needed <= INITIAL_CAPACITY {
                Box::new(Emitter::new(device, camera))
            } else {
                Box::new(Emitter::with_capacity(device, camera, needed, CAPACITY))
            }
        });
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
