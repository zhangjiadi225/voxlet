//! The posed source, projection bounds and paint order are independent of the
//! effect clock. Keep them resident across holds, reverse playback and seeks.
mod compute;
mod sampling;

use super::{blended_pipeline, instance_budget};
use crate::{morph, pipelines, surfel_rt::SurfelRendererState};
use compute::{Kernels, Plan, Scratch};
use glam::Vec3;
pub(crate) use sampling::Sources;
use voxlet_format::ParticleMotion;
use voxlet_sim::SimFrameSnapshot;

pub(crate) struct Replaced {
    pub cards: Vec<bool>,
    pub bricks: Vec<bool>,
    pub surfels: Vec<bool>,
    pub layers: Vec<bool>,
}

impl Replaced {
    fn new(frame: &SimFrameSnapshot) -> Self {
        Self {
            cards: vec![false; frame.card_instances.len()],
            bricks: vec![false; frame.brick_instances.len()],
            surfels: vec![false; frame.surfel_instances.len()],
            layers: vec![false; frame.layer_instances.len()],
        }
    }
}

pub(crate) struct Renderer {
    pipeline: wgpu::RenderPipeline,
    kernels: Kernels,
    inputs: sampling::Inputs,
    plan: Plan,
    clocks: Vec<[f32; 2]>,
    basis: (Vec3, Vec3, Vec3),
    count: usize,
    scratch: Option<Scratch>,
    #[cfg(test)]
    rebuilds: u32,
}

impl Renderer {
    pub(crate) fn new(
        device: &wgpu::Device,
        scene: &wgpu::BindGroupLayout,
        surface: &wgpu::ComputePipeline,
    ) -> Self {
        let kernels = Kernels::new(device, scene, surface);
        Self {
            pipeline: blended_pipeline(
                device,
                scene,
                pipelines::ACTOR_PARTICLES_WGSL_SOURCE,
                "voxlet-actor-particles",
                Some(&kernels.clock_layout),
                wgpu::BlendState::ALPHA_BLENDING,
                &wgpu::vertex_attr_array![0 => Uint32x4],
            ),
            kernels,
            inputs: sampling::Inputs::new(),
            plan: Plan::new(device),
            clocks: Vec::new(),
            basis: Default::default(),
            count: 0,
            scratch: None,
            #[cfg(test)]
            rebuilds: 0,
        }
    }

    pub(crate) fn clear_sources(&mut self) {
        self.inputs.clear_sources();
        if let Some(scratch) = &mut self.scratch {
            scratch.parts.clear();
        }
    }

    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        mut sources: Sources<'_>,
    ) -> Option<Replaced> {
        self.inputs.clear();
        self.plan.clear();
        self.clocks.clear();
        self.count = 0;
        let frame = sources.snapshot;
        let mut replaced = Replaced::new(frame);
        self.basis = morph::camera_basis_from_state(frame.camera);
        let limit = instance_budget(device);
        let cues = sources.cues;
        for (i, cue) in cues.iter().enumerate() {
            if cue.progress <= 0. || cue.progress >= 1. {
                continue;
            }
            let budget = (limit - self.count) / (cues.len() - i);
            // Reserve a stable slot through the flash. Sampling density and
            // seeds must not depend on instantaneous glow intensity.
            let glow = matches!(
                cue.motion,
                ParticleMotion::Eclipse | ParticleMotion::Transit | ParticleMotion::Scan
            );
            let slots = budget.saturating_sub(usize::from(glow));
            if slots == 0 {
                continue;
            }
            let first = self.inputs.count;
            sources.collect(
                device,
                cue,
                self.basis,
                slots,
                &mut replaced,
                &mut self.inputs,
            );
            let count = self.inputs.count - first;
            if count == 0 {
                continue;
            }
            let divisions = ((slots.min(8192) / count) as f32).sqrt().clamp(1., 4.) as usize;
            self.plan.actor(
                [
                    first as u32,
                    count as u32,
                    self.count as u32,
                    divisions as u32,
                ],
                glow,
                self.clocks.len() as u32,
            );
            self.count += count * divisions * divisions + usize::from(glow);
            let kind = match cue.motion {
                ParticleMotion::Eclipse => 0.,
                ParticleMotion::Transit => 1.,
                ParticleMotion::Ripple => 2.,
                ParticleMotion::Wind => 3.,
                ParticleMotion::Sand => 4.,
                ParticleMotion::Levitate => 5.,
                ParticleMotion::Scan => 6.,
                ParticleMotion::Breathe => 7.,
            };
            self.clocks.push([kind, cue.progress]);
        }
        (self.count > 0).then_some(replaced)
    }

    pub(crate) fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::BindGroup,
        camera: &wgpu::BindGroup,
        surfaces: &SurfelRendererState,
    ) {
        let dims = [self.count, self.clocks.len(), self.plan.words.len()];
        if self.scratch.as_ref().is_none_or(|s| !s.fits(dims)) {
            self.scratch = Some(Scratch::new(device, &self.kernels, dims));
        }
        let scratch = self.scratch.as_mut().unwrap();
        scratch.clock_pose.write(
            queue,
            &scratch.clocks,
            0,
            bytemuck::cast_slice(&self.clocks),
        );
        let mut changed = scratch
            .steps_pose
            .write(queue, &scratch.steps, 0, &self.plan.words);
        changed |= scratch.basis != self.basis;
        scratch.basis = self.basis;
        changed |= scratch.bind_inputs(
            device,
            queue,
            &mut self.kernels,
            &self.inputs.parts,
            surfaces,
        );
        if changed {
            self.kernels
                .run(encoder, scene, camera, scratch, &self.plan);
            #[cfg(test)]
            {
                self.rebuilds += 1;
            }
        }
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, scene: &wgpu::BindGroup) {
        let scratch = self.scratch.as_ref().unwrap();
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, scene, &[]);
        pass.set_bind_group(1, &scratch.clock_group, &[]);
        pass.set_vertex_buffer(0, scratch.records.slice(..));
        pass.draw(0..6, 0..self.count as u32);
    }
}

#[cfg(test)]
mod tests;
