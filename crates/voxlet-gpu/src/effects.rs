//! Depth-tested, camera-aligned effects on the virtual pixel grid.
//! Authored tracks and optional host primitives share the same GPU pipeline.
pub(super) mod actor_particles;
mod geometry;
#[cfg(test)]
mod tests;
mod timeline;

use super::VoxletGpuRenderer;
pub(super) use timeline::EffectTimeline;
pub use timeline::{EffectAnchor, EffectCommand, EffectKind, EffectTrack};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_sim::{observation::ActorPose, SimFrameSnapshot};
use wgpu::{Buffer, BufferUsages, Device, RenderPipeline};

/// Number of floats per low-level effect primitive, shared with the host bridge.
pub const STRIDE: usize = 16;

pub(super) struct ViewEffects {
    pipeline: RenderPipeline,
    submitted_projection: Option<[[f32; 4]; 4]>,
    authored: Batch,
    host: Batch,
    pending_host: Vec<f32>,
}

// Keep the submitted layers on the GPU until the next playback draw. A live
// observation between draws must see neither pending edits nor their clears.
#[derive(Default)]
struct Batch {
    buffer: Option<Buffer>,
    count: u32,
}

impl Batch {
    fn write(&mut self, device: &Device, queue: &wgpu::Queue, data: &[f32]) {
        self.count = (data.len() / STRIDE) as u32;
        if self.count == 0 {
            return;
        }
        let size = size_of_val(data) as u64;
        if self.buffer.as_ref().is_none_or(|buf| buf.size() < size) {
            self.buffer = Some(
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("voxlet-view-effects"),
                    size: size
                        .next_power_of_two()
                        .min(device.limits().max_buffer_size),
                    usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
            );
        }
        queue.write_buffer(self.buffer.as_ref().unwrap(), 0, bytemuck::cast_slice(data));
    }
}

fn effect_pipeline(
    device: &Device,
    scene: &wgpu::BindGroupLayout,
    source: &'static str,
    label: &'static str,
) -> RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(scene)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: (STRIDE * size_of::<f32>()) as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl ViewEffects {
    fn new(device: &Device, scene: &wgpu::BindGroupLayout) -> Self {
        let pipeline = effect_pipeline(
            device,
            scene,
            super::pipelines::VIEW_EFFECTS_WGSL_SOURCE,
            "voxlet-view-effects",
        );
        Self::empty(pipeline)
    }

    /// Share the compiled pipeline. A preview must not write into submitted
    /// vertex buffers or consume host primitives queued for the next draw.
    pub(super) fn for_preview(&self) -> Self {
        Self::empty(self.pipeline.clone())
    }

    fn empty(pipeline: RenderPipeline) -> Self {
        Self {
            pipeline,
            submitted_projection: None,
            authored: Batch::default(),
            host: Batch::default(),
            pending_host: Vec::new(),
        }
    }

    pub(super) fn begin_draw(
        &mut self,
        device: &Device,
        queue: &wgpu::Queue,
        timeline: &mut EffectTimeline,
        projection: [[f32; 4]; 4],
    ) {
        // Consume each pending layer exactly once, retaining its CPU capacity.
        self.authored
            .write(device, queue, bytemuck::cast_slice(&timeline.quads));
        timeline.quads.clear();
        self.host.write(device, queue, &self.pending_host);
        self.pending_host.clear();
        self.submitted_projection = Some(projection);
    }

    fn ready(&self) -> impl Iterator<Item = &Batch> {
        [&self.authored, &self.host]
            .into_iter()
            .filter(|layer| layer.count > 0)
    }

    pub(super) fn visible(&self, projection: &[[f32; 4]; 4]) -> bool {
        // Batches have already been projected. Never pin them to a different camera
        // during inspection, and never consume a pending draw from an observation.
        self.submitted_projection.as_ref() == Some(projection) && self.ready().next().is_some()
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, scene: &wgpu::BindGroup) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, scene, &[]);
        for layer in self.ready() {
            pass.set_vertex_buffer(0, layer.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..6, 0..layer.count);
        }
    }
}

fn instance_budget(device: &Device) -> usize {
    VoxletLimits::default()
        .max_instances_per_frame
        .min((device.limits().max_buffer_size / size_of::<[f32; STRIDE]>() as u64) as usize)
}

impl EffectCommand {
    /// Preflight one command without installing a timeline or requiring a GPU.
    /// Concurrent clips and device limits are checked again on actual playback.
    pub fn check_bindings(self, bundle: &VoxletWorldBundle) -> Result<(), String> {
        // Cancel depends on a previous play. Only the live timeline knows
        // whether that clip is still active at the point of dispatch.
        if !matches!(self, Self::Play { .. }) {
            return Ok(());
        }
        EffectTimeline::default().apply(
            bundle,
            self,
            VoxletLimits::default().max_instances_per_frame,
        )
    }
}

impl VoxletGpuRenderer {
    /// Project a fixed plane's texture without changing its world-space footprint.
    /// Input uses top-left UVs. The last row is [g, h, 1], so the minimum
    /// homogeneous denominator over the unit square occurs at a corner.
    pub fn set_card_uv_projection(&mut self, id: &str, coefficients: &[f32]) -> Result<(), String> {
        let card = self
            .card_frame_offsets
            .iter_mut()
            .find(|meta| meta.card_id == id)
            .ok_or_else(|| format!("unknown card: {id}"))?;
        if (card.facing_code & 63) != 1 {
            return Err("UV projection requires a fixed plane".into());
        }
        card.uv_projection = match coefficients {
            [] => super::types::IDENTITY_UV,
            &[a, b, c, d, e, f, g, h]
                if coefficients.iter().all(|v| v.is_finite())
                    && (1.0 + g.abs() + h.abs()).is_finite()
                    && (a.abs() + b.abs() + c.abs()).is_finite()
                    && (d.abs() + e.abs() + f.abs()).is_finite()
                    && 1.0 + g.min(0.0) + h.min(0.0) > f32::EPSILON =>
            {
                [[a, b, c, g], [d, e, f, h]]
            }
            _ => return Err("expected 8 finite UV coefficients with a positive divisor".into()),
        };
        Ok(())
    }

    /// Submit low-level host primitives for one draw. Invalid input leaves
    /// the last accepted batch intact. Empty input clears only this layer.
    pub fn set_view_effects(&mut self, data: &[f32]) -> Result<(), String> {
        if data.is_empty() && self.view_effects.is_none() {
            return Ok(());
        }
        let (records, remainder) = data.as_chunks::<STRIDE>();
        if !remainder.is_empty()
            || records.len() > instance_budget(&self.device)
            || !records.iter().all(|q| {
                q.iter().all(|v| v.is_finite())
                    && (0.0..=1.0).contains(&q[6])
                    && (0.0..1.0).contains(&q[7])
                    && q[8..12].iter().all(|v| (0.0..=1.0).contains(v))
                    && (q[12] == 0.0 || q[12] == 1.0)
            })
        {
            return Err("invalid view effect buffer or instance limit exceeded".into());
        }
        let fx = self
            .view_effects
            .get_or_insert_with(|| ViewEffects::new(&self.device, &self.scene_bgl));
        data.clone_into(&mut fx.pending_host);
        Ok(())
    }

    /// Validate a whole play before replacing an instance of the same ID.
    pub fn apply_effect_command(
        &mut self,
        bundle: &VoxletWorldBundle,
        command: EffectCommand,
    ) -> Result<(), String> {
        self.timeline
            .apply(bundle, command, instance_budget(&self.device))?;
        self.timeline.quads.clear();
        Ok(())
    }

    /// Drop timelines that refer to an actor before its ID can be reused.
    pub fn forget_actor_effects(&mut self, actor_id: &str) {
        if self.timeline.forget(actor_id) {
            self.timeline.quads.clear();
        }
    }

    pub fn has_effects(&self) -> bool {
        !self.timeline.is_empty()
    }

    pub(super) fn has_pending_view_effects(&self) -> bool {
        !self.timeline.quads.is_empty()
            || self
                .view_effects
                .as_ref()
                .is_some_and(|fx| !fx.pending_host.is_empty())
    }

    /// Retire tracks and record trail positions without queuing an unsubmitted draw.
    pub fn advance_unpresented_effects(&mut self, scene_ms: u64, actors: &[ActorPose]) {
        self.timeline.advance(scene_ms, actors, None);
    }

    /// Supply the exact evaluated view that will be drawn. Offscreen actors
    /// with no sampled pose cannot silently borrow a stale world position.
    pub fn prepare_effects(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        actors: &[ActorPose],
        [width, height]: [u32; 2],
    ) {
        if !self.has_effects() {
            return;
        }
        let upscale = snapshot
            .pixel_upscale_override
            .unwrap_or(self.pixel_upscale);
        let (vw, vh) = Self::view_size(upscale, width, height);
        let camera = super::compute_camera_frustum(bundle, snapshot, vw, vh, self.light_count);
        let data = self
            .timeline
            .sample(snapshot.time_ms, actors, &camera.uniform);
        if !data.is_empty() {
            self.view_effects
                .get_or_insert_with(|| ViewEffects::new(&self.device, &self.scene_bgl));
        }
    }
}
