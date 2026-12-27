//! Cross-form transition lifetime and endpoint capture. Particle construction lives in morph.

use crate::morph::{
    build_world_morph_particles, extract_snapshot_morph_points, MorphParticle3DGpu, WorldMorphPoint,
};
use crate::{CapturedSurfelEndpoint, CrossFormMorphRuntime, VoxletGpuRenderer};
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::SimFrameSnapshot;

impl VoxletGpuRenderer {
    pub fn begin_cross_form_morph(
        &mut self,
        src_points: &[WorldMorphPoint],
        dst_bundle: &VoxletWorldBundle,
        dst_snapshot: &SimFrameSnapshot,
        duration_ms: f32,
        style: u8,
    ) {
        let dst_points = extract_snapshot_morph_points(dst_bundle, dst_snapshot, 24_000);
        let particles = build_world_morph_particles(src_points, &dst_points);
        if particles.is_empty() {
            self.cross_form_morph = None;
            return;
        }
        if particles.len() > self.particle_morph_cap {
            self.particle_morph_cap = particles.len().next_power_of_two();
            self.particle_morph_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-particle-morph-buf"),
                size: (self.particle_morph_cap * std::mem::size_of::<MorphParticle3DGpu>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue.write_buffer(
            &self.particle_morph_buf,
            0,
            bytemuck::cast_slice(&particles),
        );
        self.cross_form_morph = Some(CrossFormMorphRuntime {
            particles_len: particles.len() as u32,
            elapsed_ms: 0.0,
            duration_ms: duration_ms.clamp(40.0, 5000.0),
            style,
            blend: 0.0,
            arc_strength: 0.65,
        });
    }

    fn surfel_morph_target(&self) -> u32 {
        // One point per virtual pixel, with a floor for small models and a
        // conservative initial viewport before the first render.
        self.targets
            .as_ref()
            .map_or(512 * 512, |t| t.width.saturating_mul(t.height))
            .max(4096)
            .min(self.surfel_state.max_points_per_frame)
    }

    pub fn capture_primary_surfel_endpoint(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> Option<CapturedSurfelEndpoint> {
        self.surfel_state
            .capture_primary_endpoint(bundle, snapshot, self.surfel_morph_target())
    }

    /// Capture a single visible actor/surface pair from the supplied camera's evaluated frame.
    pub fn capture_surfel_endpoint_for(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        actor_index: u32,
        surface_id: &str,
    ) -> Option<CapturedSurfelEndpoint> {
        self.surfel_state.capture_endpoint_for(
            bundle,
            snapshot,
            actor_index,
            Some(surface_id),
            self.surfel_morph_target(),
        )
    }

    pub fn begin_surfel_cross_form_morph(
        &mut self,
        src: CapturedSurfelEndpoint,
        dst_bundle: &VoxletWorldBundle,
        dst_snapshot: &SimFrameSnapshot,
        duration_ms: f32,
        style: u8,
    ) -> bool {
        let [dst] = dst_snapshot.surfel_instances.as_slice() else {
            return false;
        };
        let Some(surface) = dst_bundle.surfels.get(dst.surfel_index as usize) else {
            return false;
        };
        self.begin_surfel_cross_form_morph_for(
            src,
            dst_bundle,
            dst_snapshot,
            dst.actor_index,
            &surface.id,
            duration_ms,
            style,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_surfel_cross_form_morph_for(
        &mut self,
        src: CapturedSurfelEndpoint,
        dst_bundle: &VoxletWorldBundle,
        dst_snapshot: &SimFrameSnapshot,
        actor_index: u32,
        surface_id: &str,
        duration_ms: f32,
        style: u8,
    ) -> bool {
        let Some(draw) = dst_snapshot.surfel_instances.iter().find(|d| {
            d.actor_index == actor_index
                && dst_bundle
                    .surfels
                    .get(d.surfel_index as usize)
                    .is_some_and(|s| s.id == surface_id)
        }) else {
            return false;
        };
        self.cross_form_morph = None;
        self.surfel_state.begin_surfel_morph(
            &self.device,
            src,
            dst_bundle,
            dst_snapshot,
            draw,
            duration_ms,
            style,
            self.surfel_morph_target(),
        )
    }

    pub fn advance_cross_form_morph(
        &mut self,
        dt_ms: f32,
        curve_p1: [f32; 2],
        curve_p2: [f32; 2],
        arc_strength: f32,
    ) -> bool {
        if self.surfel_state.surfel_morph.is_some() {
            return self
                .surfel_state
                .advance_surfel_morph(dt_ms, curve_p1, curve_p2, arc_strength);
        }
        let Some(cf) = self.cross_form_morph.as_mut() else {
            return false;
        };
        cf.elapsed_ms += dt_ms.max(0.0);
        if cf.elapsed_ms >= cf.duration_ms {
            self.cross_form_morph = None;
            return false;
        }
        let u = (cf.elapsed_ms / cf.duration_ms.max(40.0)).clamp(0.0, 1.0);
        cf.blend = voxlet_sim::math::eval_cubic_bezier(
            curve_p1[0],
            curve_p1[1],
            curve_p2[0],
            curve_p2[1],
            u,
        );
        cf.arc_strength = arc_strength.clamp(0.0, 1.5);
        true
    }

    pub fn is_cross_form_morph_active(&self) -> bool {
        self.cross_form_morph.is_some() || self.surfel_state.surfel_morph.is_some()
    }

    pub fn cancel_cross_form_morph(&mut self) {
        self.cross_form_morph = None;
        self.surfel_state.surfel_morph = None;
    }
}
