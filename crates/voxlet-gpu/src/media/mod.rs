//! Native-resolution media rendering, independent of the world G-buffer.
mod compositor;
mod particle;
mod textures;

#[cfg(test)]
mod tests;

pub use crate::readback::MAX_FRAMES_IN_FLIGHT;
pub use particle::ParticleFieldRenderer;
pub use textures::{
    decode_plan_planes, MediaTextureKey, MediaTexturePool, PredecodedFrame, TexturePlane,
    DEFAULT_BUDGET_BYTES,
};

use crate::{readback::AsyncReadbackRing, GpuError};
use compositor::{Compositor, Frame, Params, Targets};
use particle::LayerDraw;
use std::{mem::swap, path::Path, time::Instant};
use textures::{check_size, plan_inputs, LayerInputs};
use voxlet_format::media::MediaTimeBase;
use voxlet_sim::media::MediaFramePlan;

#[derive(Clone, Copy, Debug, Default)]
pub enum MediaBackdrop {
    #[default]
    Transparent,
    Solid([u8; 4]),
    Checkerboard,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MediaRenderStats {
    pub width: u32,
    pub height: u32,
    pub layers_drawn: usize,
    /// Logical layers, counted once even when a field mixes two candidates.
    pub aligned_dense_layers: usize,
    pub gaussian_splat_layers: usize,
    pub source_ref_layers: usize,
    pub composite_layers: usize,
    /// Submitted texel samples, before alpha and offscreen culling.
    pub particles_drawn: usize,
    pub pool_allocated_bytes: usize,
    pub pool_peak_bytes: usize,
    pub decode_ms: f64,
    pub upload_ms: f64,
    /// CPU time encoding draws, copy and submission, not a GPU timestamp.
    pub gpu_submit_ms: f64,
    /// Host time waiting for and unpacking the oldest submitted copy.
    pub readback_ms: f64,
    /// Latency through completion, including time in the readback queue.
    pub render_ms: f64,
}

struct PendingFrame {
    frame_id: u32,
    draw_start: Instant,
    stats: MediaRenderStats,
}

pub struct MediaRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pool: MediaTexturePool,
    compositor: Compositor,
    particles: ParticleFieldRenderer,
    targets: Option<Targets>,
    readback: AsyncReadbackRing<PendingFrame>,
    asset_revision: u64,
    time_base: MediaTimeBase,
}

const SHADER: &str = concat!(
    include_str!("../shaders/srgb.wgsl"),
    "\n",
    include_str!("shaders/media_composite.wgsl"),
    "\n",
    include_str!("shaders/media_splat.wgsl")
);

impl MediaRenderer {
    pub fn new_headless(budget_bytes: usize) -> Result<Self, GpuError> {
        let (device, queue, _info) = pollster::block_on(crate::headless::headless_device())?;
        Ok(Self::new(device, queue, budget_bytes))
    }

    pub fn new(device: wgpu::Device, queue: wgpu::Queue, budget_bytes: usize) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("media"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        Self {
            compositor: Compositor::new(&device, &module),
            particles: ParticleFieldRenderer::new(&device, &module),
            device,
            queue,
            pool: MediaTexturePool::new(budget_bytes),
            targets: None,
            readback: AsyncReadbackRing::default(),
            asset_revision: 0,
            time_base: MediaTimeBase { num: 1, den: 1000 },
        }
    }

    /// Plans carry timestamps but no clock or revision. Set these once per project
    /// or clip. Standalone callers without metadata use millisecond ticks.
    pub fn set_timeline(
        &mut self,
        revision: u64,
        time_base: MediaTimeBase,
    ) -> Result<(), GpuError> {
        time_base
            .validate()
            .map_err(|s| GpuError::Media(s.into()))?;
        self.asset_revision = revision;
        self.time_base = time_base;
        Ok(())
    }

    pub fn render_plan_to_rgba8(
        &mut self,
        root_dir: &Path,
        plan: &MediaFramePlan,
        source_frame_path: Option<&Path>,
        backdrop: MediaBackdrop,
    ) -> Result<(Vec<u8>, MediaRenderStats), GpuError> {
        if self.in_flight_frames() != 0 {
            return Err(GpuError::Media(
                "drain queued frames before synchronous rendering".into(),
            ));
        }
        // Immediate receive reuses a single lazily allocated slot.
        let start = Instant::now();
        let layers = plan_inputs(root_dir, plan, source_frame_path)?;
        self.submit(
            plan,
            layers,
            backdrop,
            start.elapsed().as_secs_f64() * 1000.,
            |gpu, key, files, decode_ms| {
                gpu.pool
                    .load(&gpu.device, &gpu.queue, key, files, decode_ms)
            },
        )?;
        let (_, rgba, stats) = self.recv_completed_frame()?;
        Ok((rgba, stats))
    }

    pub fn in_flight_frames(&self) -> usize {
        self.readback.in_flight()
    }

    /// Enqueue up to MAX_FRAMES_IN_FLIGHT without waiting or reading files.
    pub fn enqueue_plan(
        &mut self,
        frame: PredecodedFrame,
        backdrop: MediaBackdrop,
    ) -> Result<(), GpuError> {
        self.submit(
            &frame.plan,
            frame.layers,
            backdrop,
            frame.decode_ms,
            |gpu, key, plane, _| {
                gpu.pool
                    .load_predecoded(&gpu.device, &gpu.queue, key, plane)
            },
        )
    }

    /// Returns the oldest submitted frame id, tightly packed pixels and its own statistics.
    pub fn recv_completed_frame(&mut self) -> Result<(u32, Vec<u8>, MediaRenderStats), GpuError> {
        let start = Instant::now();
        let (rgba, pending) = self.readback.recv_oldest(&self.device)?;
        let mut stats = pending.stats;
        stats.readback_ms = start.elapsed().as_secs_f64() * 1000.;
        stats.render_ms =
            stats.decode_ms + stats.upload_ms + pending.draw_start.elapsed().as_secs_f64() * 1000.;
        Ok((pending.frame_id, rgba, stats))
    }

    fn submit<T>(
        &mut self,
        plan: &MediaFramePlan,
        layers: Vec<LayerInputs<T>>,
        backdrop: MediaBackdrop,
        decode_ms: f64,
        mut upload: impl FnMut(
            &mut Self,
            MediaTextureKey,
            T,
            &mut f64,
        ) -> Result<wgpu::TextureView, GpuError>,
    ) -> Result<(), GpuError> {
        if self.readback.is_full() {
            return Err(GpuError::Media(
                "receive a completed frame before submitting another".into(),
            ));
        }
        let [width, height] = plan.canvas;
        check_size(&self.device, plan.canvas)?;
        let row = (width as u64 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64);
        if row * height as u64 > self.device.limits().max_buffer_size.min(u32::MAX as u64) {
            return Err(GpuError::Media(
                "canvas exceeds device readback limit".into(),
            ));
        }
        let upload_start = Instant::now();
        let mut sync_decode_ms = 0.;
        let mut views = Vec::with_capacity(layers.len());
        for layer in layers {
            let id = layer.layer.map_or("", |i| plan.layers[i].layer_id.as_str());
            views.push(layer.map(|plane, data| {
                let key = MediaTextureKey {
                    asset_revision: self.asset_revision,
                    layer_id: id.into(),
                    frame_id: plan.frame_id,
                    plane,
                };
                upload(self, key, data, &mut sync_decode_ms)
            })?);
        }
        // File-backed synchronous loads may have decoded cache misses during upload.
        let stats = MediaRenderStats {
            width,
            height,
            decode_ms: decode_ms + sync_decode_ms,
            upload_ms: upload_start.elapsed().as_secs_f64() * 1000. - sync_decode_ms,
            pool_allocated_bytes: self.pool.allocated_bytes(),
            pool_peak_bytes: self.pool.peak_bytes(),
            ..Default::default()
        };
        self.draw_layers(plan, views, backdrop, stats)
    }

    fn draw_layers(
        &mut self,
        plan: &MediaFramePlan,
        views: Vec<LayerInputs<wgpu::TextureView>>,
        backdrop: MediaBackdrop,
        mut stats: MediaRenderStats,
    ) -> Result<(), GpuError> {
        let draw_start = Instant::now();
        let device = &self.device;
        if self
            .targets
            .as_ref()
            .is_none_or(|t| [t.output.width(), t.output.height()] != plan.canvas)
        {
            self.targets = Some(Targets::new(device, plan.canvas));
        }
        let targets = self.targets.as_mut().unwrap();
        let a = &mut targets.hdr_a;
        let b = &mut targets.hdr_b;
        let c = &self.compositor;
        let mut frame = Frame {
            device,
            compositor: c,
            encoder: device.create_command_encoder(&Default::default()),
            params: Params::background(plan, backdrop),
        };
        frame.draw(&c.background, a, &[], false, 3);
        let mut mix = 0.;
        for inputs in views {
            if let Some(index) = inputs.layer {
                frame.params.set_layer(&plan.layers[index], mix);
            }
            let color = &inputs.color;
            let emission = inputs.emission.as_ref().unwrap_or(color);
            // Resolve an earlier field at this z boundary before branching again.
            if mix > 0. && inputs.draw != LayerDraw::Composite {
                let tmp = targets.scratch.as_mut().unwrap();
                frame.pair(&c.resolve, a, b, tmp);
                swap(a, tmp);
                mix = 0.;
            }
            match inputs.draw {
                LayerDraw::AlignedDense => {
                    stats.particles_drawn +=
                        self.particles
                            .render_aligned(&mut frame, [color, emission], a, b);
                    stats.aligned_dense_layers += 1;
                    swap(a, b);
                }
                LayerDraw::Dense { stride, radius_px } => {
                    let tmp = targets
                        .scratch
                        .get_or_insert_with(|| Targets::hdr(device, plan.canvas));
                    stats.particles_drawn += self.particles.render_dense(
                        &mut frame,
                        [color, emission],
                        stride,
                        radius_px,
                        tmp,
                    )? as usize;
                    frame.pair(&c.particles, tmp, a, b);
                    stats.gaussian_splat_layers += 1;
                    swap(a, b);
                }
                LayerDraw::Field(index) => {
                    let field = &plan.fields[index];
                    let tmp = targets
                        .scratch
                        .get_or_insert_with(|| Targets::hdr(device, plan.canvas));
                    let elapsed = plan.pts.abs_diff(field.state.start_pts) as f64
                        * self.time_base.num as f64
                        / self.time_base.den as f64;
                    stats.particles_drawn += self.particles.render(
                        &mut frame,
                        field,
                        elapsed as f32,
                        [color, emission, inputs.mask.as_ref().unwrap_or(color)],
                        tmp,
                    )? as usize;
                    stats.gaussian_splat_layers += 1;
                    // Same lower stack in both candidates. B replaces just this layer.
                    frame.pair(&c.particles, tmp, a, b);
                    frame.layer(color, emission, a, tmp);
                    swap(a, tmp);
                    mix = field.mix_factor.clamp(0., 1.);
                }
                LayerDraw::Source | LayerDraw::Composite => {
                    if inputs.draw == LayerDraw::Source {
                        stats.source_ref_layers += 1;
                    } else {
                        stats.composite_layers += 1;
                    }
                    if mix > 0. {
                        let tmp = targets.scratch.as_mut().unwrap();
                        for dst in [&mut *a, &mut *b] {
                            frame.layer(color, emission, dst, tmp);
                            swap(dst, tmp);
                        }
                    } else {
                        frame.layer(color, emission, a, b);
                        swap(a, b);
                    }
                }
            }
            stats.layers_drawn += 1;
        }
        frame.params.placement[3] = mix;
        frame.pair(
            &c.output,
            a,
            if mix > 0. { b } else { a },
            &targets.output.create_view(&Default::default()),
        );
        let pending = self.readback.submit(
            device,
            &self.queue,
            frame.encoder,
            &targets.output,
            PendingFrame {
                frame_id: plan.frame_id,
                draw_start,
                stats,
            },
        )?;
        pending.stats.gpu_submit_ms = draw_start.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }
}
