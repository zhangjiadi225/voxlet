use super::compositor::{pipeline, Frame, HDR};
use crate::GpuError;
use voxlet_format::media::{FieldEffect, ParticleSampling};
use voxlet_sim::media::ParticleFieldPlan;
use wgpu::TextureView;

pub struct ParticleFieldRenderer {
    splat: wgpu::RenderPipeline,
    dense_splat: wgpu::RenderPipeline,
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
        }
    }

    pub(super) fn render_dense(
        &self,
        frame: &mut Frame<'_>,
        [color, emission]: [&TextureView; 2],
        stride: u32,
        radius_px: f32,
        target: &TextureView,
    ) -> Result<u32, GpuError> {
        let stride = stride.max(1);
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
        let stride = match spec.map(|s| s.sampling).unwrap_or_default() {
            ParticleSampling::Texel => 1,
            ParticleSampling::Stride(n) => n,
        };
        if stride == 0 || !state.is_valid() {
            return Err(GpuError::Media("invalid particle field or stride".into()));
        }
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
        let radius = if state.radius_px > 0.0 {
            state.radius_px
        } else {
            spec.map_or(2.0, |s| s.radius_px)
        };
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
