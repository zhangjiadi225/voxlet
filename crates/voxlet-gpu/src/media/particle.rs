use super::compositor::{Frame, Params, HDR};
use crate::pipelines::flat_pipeline as pipeline;
use crate::GpuError;
use voxlet_format::media::{FieldEffect, ParticleSampling, ReconstructionMode};
use voxlet_sim::media::{MediaFramePlan, ParticleFieldPlan, VisibleLayerPlan};
use wgpu::TextureView;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LayerDraw {
    Source,
    Composite,
    AlignedDense,
    Dense { stride: u32, radius_px: f32 },
    Field(usize),
}

impl LayerDraw {
    pub fn for_layer(plan: &MediaFramePlan, layer: &VisibleLayerPlan) -> Result<Self, GpuError> {
        let active = plan.fields.iter().enumerate().find(|(_, f)| {
            f.state.layer_id == layer.layer_id
                && f.mix_factor > 0.
                && f.state.amount > 0.
                && f.state.start_pts <= plan.pts
        });
        if plan.reconstruction_mode != ReconstructionMode::DenseParticleField {
            return Ok(active.map_or(Self::Composite, |(i, _)| Self::Field(i)));
        }
        let (stride, radius_px) = match active {
            Some((i, field)) if field.state.displacement_px != 0. => return Ok(Self::Field(i)),
            Some((_, field)) => sampling(field, 0.95)?,
            None => (1, 0.95),
        };
        if stride == 1 && radius_px < 1. && Params::pixel_aligned(layer.transform_2d) {
            Ok(Self::AlignedDense)
        } else {
            Ok(Self::Dense { stride, radius_px })
        }
    }
}

fn sampling(field: &ParticleFieldPlan, default_radius: f32) -> Result<(u32, f32), GpuError> {
    let spec = field.spec.as_ref();
    let stride = match spec.map(|s| s.sampling).unwrap_or_default() {
        ParticleSampling::Texel => 1,
        ParticleSampling::Stride(n) => n,
    };
    if stride == 0 || !field.state.is_valid() {
        return Err(GpuError::Media("invalid particle field or stride".into()));
    }
    let radius = if field.state.radius_px > 0.0 {
        field.state.radius_px
    } else {
        spec.map_or(default_radius, |s| s.radius_px)
    };
    Ok((stride, radius))
}

pub struct ParticleFieldRenderer {
    splat: wgpu::RenderPipeline,
    dense_splat: wgpu::RenderPipeline,
    aligned_dense: wgpu::RenderPipeline,
}

impl ParticleFieldRenderer {
    pub(super) fn new(device: &wgpu::Device, module: &wgpu::ShaderModule) -> Self {
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        Self {
            splat: pipeline(
                device,
                module,
                "splat_vertex",
                "splat_fragment",
                HDR,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            dense_splat: pipeline(
                device,
                module,
                "splat_dense_vertex",
                "splat_dense_fragment",
                HDR,
                Some(additive),
            ),
            aligned_dense: pipeline(
                device,
                module,
                "full",
                "splat_dense_aligned_fragment",
                HDR,
                None,
            ),
        }
    }

    pub(super) fn render_aligned(
        &self,
        frame: &mut Frame<'_>,
        [color, emission]: [&TextureView; 2],
        previous: &TextureView,
        target: &TextureView,
    ) -> usize {
        frame.draw(
            &self.aligned_dense,
            target,
            &[(1, color), (2, previous), (3, emission)],
            false,
            3,
        );
        frame.params.rect[2] as usize * frame.params.rect[3] as usize
    }

    pub(super) fn render_dense(
        &self,
        frame: &mut Frame<'_>,
        [color, emission]: [&TextureView; 2],
        stride: u32,
        radius_px: f32,
        target: &TextureView,
    ) -> Result<u32, GpuError> {
        let p = &mut frame.params;
        let count = (p.rect[2] as u32).div_ceil(stride) * (p.rect[3] as u32).div_ceil(stride);
        let vertices = count
            .checked_mul(6)
            .ok_or_else(|| GpuError::Media("dense particle field too large".into()))?;
        p.flags[3] = stride;
        p.splat = [radius_px.max(0.75), 1.0, 0.0, 0.0];
        frame.draw(
            &self.dense_splat,
            target,
            &[(1, color), (3, emission)],
            false,
            vertices,
        );
        Ok(count)
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        field: &ParticleFieldPlan,
        elapsed: f32,
        [color, emission, mask]: [&TextureView; 3],
        target: &TextureView,
    ) -> Result<u32, GpuError> {
        let spec = field.spec.as_ref();
        let state = &field.state;
        let (stride, radius) = sampling(field, 2.0)?;
        let p = &mut frame.params;
        let count = (p.rect[2] as u32).div_ceil(stride) * (p.rect[3] as u32).div_ceil(stride);
        let vertices = count
            .checked_mul(6)
            .ok_or_else(|| GpuError::Media("particle field too large".into()))?;
        p.flags[2] = u32::from(spec.is_some_and(|s| s.mask.is_some()));
        p.flags[3] = stride;
        p.field = [
            state.origin_px[0],
            state.origin_px[1],
            state.amount,
            state.displacement_px,
        ];
        p.splat = [radius, spec.map_or(1.0, |s| s.opacity), elapsed, 0.0];
        p.random[0] = state.seed.wrapping_add(spec.map_or(0, |s| s.seed));
        p.random[1] = match state.effect {
            FieldEffect::Burst => 0,
            FieldEffect::Disturb => 1,
            FieldEffect::Vortex => 2,
            FieldEffect::Reform => 3,
        };
        frame.draw(
            &self.splat,
            target,
            &[(1, color), (3, emission), (5, mask)],
            true,
            vertices,
        );
        Ok(count)
    }
}
