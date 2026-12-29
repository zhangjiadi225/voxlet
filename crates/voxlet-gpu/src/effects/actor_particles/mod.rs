//! Collect a posed actor's visible source draws, then animate them as a single
//! volume. No emitter state, frame history or per-asset animation data.
mod sampling;

use super::{effect_pipeline, instance_budget, Batch};
use crate::{morph, pipelines};
use glam::Vec3;
pub(crate) use sampling::Sources;
use voxlet_format::ParticleMotion;
use voxlet_sim::{ActorParticleFrame, SimFrameSnapshot};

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
    batch: Batch,
    records: Vec<[[f32; 4]; 4]>,
    points: Vec<sampling::Sample>,
}

impl Renderer {
    pub(crate) fn new(device: &wgpu::Device, scene: &wgpu::BindGroupLayout) -> Self {
        Self {
            pipeline: effect_pipeline(
                device,
                scene,
                pipelines::ACTOR_PARTICLES_WGSL_SOURCE,
                "voxlet-actor-particles",
            ),
            batch: Batch::default(),
            records: Vec::new(),
            points: Vec::new(),
        }
    }

    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut sources: Sources<'_>,
    ) -> Option<Replaced> {
        self.records.clear();
        let frame = sources.snapshot;
        let mut replaced = Replaced::new(frame);
        let basis = morph::camera_basis_from_state(frame.camera);
        let limit = instance_budget(device);
        for (i, cue) in frame.actor_particles.iter().enumerate() {
            let budget = (limit - self.records.len()) / (frame.actor_particles.len() - i);
            // Reserve a stable slot throughout the cue. Changing the sample
            // count at the flash would reshuffle the texture grid and seeds.
            let glow = matches!(
                cue.motion,
                ParticleMotion::Eclipse | ParticleMotion::Transit | ParticleMotion::Scan
            );
            let slots = budget.saturating_sub(usize::from(glow));
            if slots == 0 {
                continue;
            }
            self.points.clear();
            sources.collect(cue, basis, slots, &mut replaced, &mut self.points);
            if !self.points.is_empty() {
                self.pack(cue, basis, slots, glow);
            }
        }
        if self.records.is_empty() {
            return None;
        }
        self.batch
            .write(device, queue, bytemuck::cast_slice(&self.records));
        Some(replaced)
    }

    fn pack(
        &mut self,
        cue: &ActorParticleFrame,
        (right, up, forward): (Vec3, Vec3, Vec3),
        slots: usize,
        glow: bool,
    ) {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for point in &mut self.points {
            let world = point.pos;
            let p = Vec3::new(world.dot(right), world.dot(up), world.dot(forward));
            point.pos = p;
            min = min.min(p);
            max = max.max(p);
        }
        let mid = (min + max) * 0.5;
        let center = right * mid.x + up * mid.y + forward * mid.z;
        let extent = (max - mid)
            .truncate()
            .max_element()
            .max(self.points[0].size * 0.5)
            .max(0.0001);
        let bounds = center.extend(extent).to_array();
        // The codes here are private to actor_particles.wgsl, not serialized.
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
        if glow {
            self.records
                .push([[0.; 4], [0.; 4], bounds, [kind, cue.progress, 0., 1.]]);
        }
        // Give tiny pixel drawings a fine-grained plume while preserving their
        // footprint. Share the same cap as the full-resolution 3D assets.
        let subdivisions = ((slots.min(8192) / self.points.len()) as f32)
            .sqrt()
            .clamp(1., 4.) as usize;
        // Order the source points before subdivision. Treat projection noise
        // on coplanar layers as a tie so their paint order is preserved.
        if max.z - min.z > extent * 0.00001 {
            self.points.sort_by(|a, b| b.pos.z.total_cmp(&a.pos.z));
        }
        for point in &self.points {
            let color = point.rgba.map(|v| v as f32 / 255.);
            let p = (point.pos - mid) / extent;
            let diameter = point.size / (extent * subdivisions as f32);
            for y in 0..subdivisions {
                for x in 0..subdivisions {
                    let offset = |n: usize| (n as f32 + 0.5 - subdivisions as f32 * 0.5) * diameter;
                    let seed = (point.address * 16 + y * 4 + x) as f32;
                    self.records.push([
                        [p.x + offset(x), p.y + offset(y), p.z, diameter],
                        color,
                        bounds,
                        [kind, cue.progress, seed, 0.],
                    ]);
                }
            }
        }
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, scene: &wgpu::BindGroup) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, scene, &[]);
        pass.set_vertex_buffer(0, self.batch.buffer.as_ref().unwrap().slice(..));
        pass.draw(0..6, 0..self.batch.count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{make_card_test_bundle, new_headless_or_skip};
    use voxlet_sim::{packet::HostPacket, VoxletSimulation};

    #[test]
    fn actor_particles_do_not_replace_a_second_instance_of_the_same_card() {
        let Some(mut gpu) = new_headless_or_skip(1) else {
            return;
        };
        let mut world = make_card_test_bundle();
        let mut other = world.actors[0].clone();
        world.actors[0].initial_position[0] = -15.;
        other.initial_position[0] = 15.;
        other.id = "other".into();
        world.actors.push(other);
        gpu.try_upload_bundle(&world).unwrap();
        let mut sim = VoxletSimulation::new(world);
        sim.transparent_bg = true;
        sim.camera = (&sim.bundle.camera_presets[0]).into();
        let mut render = |sim: &mut VoxletSimulation| {
            let snapshot = sim.evaluate_snapshot();
            gpu.render_rgba8_frame(&sim.bundle, &snapshot, 192, 96)
                .unwrap()
                .0
        };
        let original = render(&mut sim);
        let hold = |motion, progress| HostPacket::SetActorParticles {
            actor_id: "pet_0".into(),
            motion,
            progress,
        };
        sim.try_apply_packet(hold(ParticleMotion::Eclipse, 0.42))
            .unwrap();
        let ring = render(&mut sim);
        assert_ne!(original, ring);
        let right = |frame: &[u8]| {
            frame
                .chunks_exact(192 * 4)
                .flat_map(|row| row[100 * 4..].iter().copied())
                .collect::<Vec<_>>()
        };
        assert!(right(&original)
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] != 0));
        assert_eq!(right(&ring), right(&original));
        sim.try_apply_packet(hold(ParticleMotion::Transit, 0.29))
            .unwrap();
        assert_ne!(render(&mut sim), ring);
        sim.try_apply_packet(hold(ParticleMotion::Eclipse, 0.42))
            .unwrap();
        assert_eq!(render(&mut sim), ring);
        sim.try_apply_packet(hold(ParticleMotion::Eclipse, 0.))
            .unwrap();
        assert_eq!(render(&mut sim), original);
    }
}
