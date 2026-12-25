//! Native-resolution media rendering, independent of the world G-buffer.
mod compositor;
mod particle;
mod textures;

#[cfg(test)]
mod tests;

pub use particle::ParticleFieldRenderer;
pub use textures::{MediaTextureKey, MediaTexturePool, TexturePlane, DEFAULT_BUDGET_BYTES};

use crate::{readback::readback_texture_rgba8, GpuError};
use compositor::{Compositor, Frame, Params, Targets};
use std::{mem::swap, path::Path, time::Instant};
use textures::{blob_path, check_size};
use voxlet_format::media::{MediaTimeBase, ReconstructionMode, Visibility};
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
    /// Submitted samples, before vertex-stage alpha and offscreen culling.
    pub particles_drawn: usize,
    pub pool_allocated_bytes: usize,
    pub pool_peak_bytes: usize,
    pub render_ms: f64,
}

pub struct MediaRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pool: MediaTexturePool,
    compositor: Compositor,
    particles: ParticleFieldRenderer,
    targets: Option<Targets>,
    asset_revision: u64,
    time_base: MediaTimeBase,
}

const SHADER: &str = concat!(
    include_str!("shaders/media_composite.wgsl"),
    "\n",
    include_str!("shaders/media_splat.wgsl")
);

impl MediaRenderer {
    pub fn new_headless(budget_bytes: usize) -> Result<Self, GpuError> {
        let (device, queue) = pollster::block_on(crate::headless_device())?;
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
        let start = Instant::now();
        let [width, height] = plan.canvas;
        let device = &self.device;
        let queue = &self.queue;
        check_size(device, plan.canvas)?;
        let row = (width as u64 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64);
        if row * height as u64 > device.limits().max_buffer_size.min(u32::MAX as u64) {
            return Err(GpuError::Media(
                "canvas exceeds device readback limit".into(),
            ));
        }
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
        let mut stats = MediaRenderStats {
            width,
            height,
            ..Default::default()
        };
        let c = &self.compositor;
        let mut frame = Frame {
            device,
            compositor: c,
            encoder: device.create_command_encoder(&Default::default()),
            params: Params::background(plan, backdrop),
        };
        frame.draw(&c.background, a, &[], false, 3);
        let key = |layer_id: &str, plane| MediaTextureKey {
            asset_revision: self.asset_revision,
            layer_id: layer_id.into(),
            frame_id: plan.frame_id,
            plane,
        };
        let mut mix = 0.;
        if plan.reconstruction_mode == ReconstructionMode::SourceReference {
            let path = source_frame_path
                .ok_or_else(|| GpuError::Media("source frame path required".into()))?;
            let color = self.pool.load(
                device,
                queue,
                key("", TexturePlane::Source),
                plan.canvas,
                path,
                None,
            )?;
            frame.layer(&color, &color, a, b);
            swap(a, b);
            stats.layers_drawn = 1;
        } else if plan.reconstruction_mode == ReconstructionMode::DenseParticleField {
            let tmp = targets
                .scratch
                .get_or_insert_with(|| Targets::hdr(device, plan.canvas));
            if plan.layers.is_empty() {
                let path = source_frame_path
                    .ok_or_else(|| GpuError::Media("source frame path required".into()))?;
                let color = self.pool.load(
                    device,
                    queue,
                    key("", TexturePlane::Source),
                    plan.canvas,
                    path,
                    None,
                )?;
                frame.params.flags[0] = 0;
                frame.params.flags[1] = 0;
                stats.particles_drawn +=
                    self.particles
                        .render_dense(&mut frame, [&color, &color], 1, 0.95, tmp)?
                        as usize;
                frame.pair(&c.particles, tmp, a, b);
                swap(a, b);
                stats.layers_drawn = 1;
            } else {
                let mut layers: Vec<_> = plan
                    .layers
                    .iter()
                    .filter(|l| {
                        l.visible && l.opacity > 0. && l.sample.visibility != Visibility::Occluded
                    })
                    .collect();
                layers.sort_by_key(|l| l.z_order);
                for layer in layers {
                    let sample = &layer.sample;
                    let r = sample.rect;
                    let size = [r.width, r.height];
                    let color = sample
                        .color
                        .as_ref()
                        .ok_or_else(|| GpuError::Media("visible layer missing color".into()))?;
                    let alpha = sample
                        .alpha
                        .as_ref()
                        .map(|v| blob_path(root_dir, v))
                        .transpose()?;
                    let mut load = |plane, blob, dims, matte| {
                        self.pool.load(
                            device,
                            queue,
                            key(&layer.layer_id, plane),
                            dims,
                            &blob_path(root_dir, blob)?,
                            matte,
                        )
                    };
                    let color = load(TexturePlane::Color, color, size, alpha.as_deref())?;
                    let emission = sample
                        .emission
                        .as_ref()
                        .map(|v| load(TexturePlane::Emission, v, size, None))
                        .transpose()?;
                    let emission = emission.as_ref().unwrap_or(&color);
                    frame.params.set_layer(layer, 0.0);
                    stats.particles_drawn += self.particles.render_dense(
                        &mut frame,
                        [&color, emission],
                        1,
                        0.95,
                        tmp,
                    )? as usize;
                    frame.pair(&c.particles, tmp, a, b);
                    swap(a, b);
                    stats.layers_drawn += 1;
                }
            }
        } else {
            let mut layers: Vec<_> = plan
                .layers
                .iter()
                .filter(|l| {
                    l.visible && l.opacity > 0. && l.sample.visibility != Visibility::Occluded
                })
                .collect();
            layers.sort_by_key(|l| l.z_order);
            for layer in layers {
                let sample = &layer.sample;
                let r = sample.rect;
                let size = [r.width, r.height];
                let color = sample
                    .color
                    .as_ref()
                    .ok_or_else(|| GpuError::Media("visible layer missing color".into()))?;
                let alpha = sample
                    .alpha
                    .as_ref()
                    .map(|v| blob_path(root_dir, v))
                    .transpose()?;
                let mut load = |plane, blob, dims, matte| {
                    self.pool.load(
                        device,
                        queue,
                        key(&layer.layer_id, plane),
                        dims,
                        &blob_path(root_dir, blob)?,
                        matte,
                    )
                };
                let color = load(TexturePlane::Color, color, size, alpha.as_deref())?;
                let emission = sample
                    .emission
                    .as_ref()
                    .map(|v| load(TexturePlane::Emission, v, size, None))
                    .transpose()?;
                let emission = emission.as_ref().unwrap_or(&color);
                frame.params.set_layer(layer, mix);
                let active = plan.fields.iter().find(|f| {
                    f.state.layer_id == layer.layer_id
                        && f.mix_factor > 0.
                        && f.state.amount > 0.
                        && f.state.start_pts <= plan.pts
                });
                if let Some(field) = active {
                    let tmp = targets
                        .scratch
                        .get_or_insert_with(|| Targets::hdr(device, plan.canvas));
                    // Resolve an earlier field at this z boundary before branching again.
                    if mix > 0. {
                        frame.pair(&c.resolve, a, b, tmp);
                        swap(a, tmp);
                    }
                    let mask = field
                        .spec
                        .as_ref()
                        .and_then(|s| s.mask.as_ref())
                        .map(|m| load(TexturePlane::Mask, m, [m.width, m.height], None))
                        .transpose()?;
                    let elapsed = plan.pts.abs_diff(field.state.start_pts) as f64
                        * self.time_base.num as f64
                        / self.time_base.den as f64;
                    stats.particles_drawn += self.particles.render(
                        &mut frame,
                        field,
                        elapsed as f32,
                        [&color, emission, mask.as_ref().unwrap_or(&color)],
                        tmp,
                    )? as usize;
                    // Same lower stack in both candidates. B replaces just this layer.
                    frame.pair(&c.particles, tmp, a, b);
                    frame.layer(&color, emission, a, tmp);
                    swap(a, tmp);
                    mix = field.mix_factor.clamp(0., 1.);
                } else if mix > 0. {
                    let tmp = targets.scratch.as_mut().unwrap();
                    for dst in [&mut *a, &mut *b] {
                        frame.layer(&color, emission, dst, tmp);
                        swap(dst, tmp);
                    }
                } else {
                    frame.layer(&color, emission, a, b);
                    swap(a, b);
                }
                stats.layers_drawn += 1;
            }
        }
        frame.params.placement[3] = mix;
        frame.pair(
            &c.output,
            a,
            if mix > 0. { b } else { a },
            &targets.output.create_view(&Default::default()),
        );
        queue.submit([frame.encoder.finish()]);
        let rgba = readback_texture_rgba8(device, queue, &targets.output, width, height)?;
        stats.pool_allocated_bytes = self.pool.allocated_bytes();
        stats.pool_peak_bytes = self.pool.peak_bytes();
        stats.render_ms = start.elapsed().as_secs_f64() * 1000.;
        Ok((rgba, stats))
    }
}
