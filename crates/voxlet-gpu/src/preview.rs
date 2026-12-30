//! Local output sampling between recorded steps. The normal playback path
//! pays no checkpoint cost. GPU allocations and content caches remain reusable.
use crate::{effects::ViewEffects, GpuError, RenderStats, VoxletGpuRenderer};
use std::mem;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::{observation::ActorPose, SimFrameSnapshot};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

impl VoxletGpuRenderer {
    /// Advance an intermediate step on a dedicated replay stage, leaving the
    /// last presented image and hit frame intact. On false nothing was consumed
    /// and the caller must draw this step normally. Always draw the final step.
    pub fn advance_replay_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        frame: &SimFrameSnapshot,
        actors: &[ActorPose],
    ) -> bool {
        if !self.can_preview(frame)
            || !bundle.chunks.is_empty()
            || !bundle.bricks.is_empty()
            || !bundle.surfels.is_empty()
            || !frame.brick_instances.is_empty()
            || !frame.surfel_instances.is_empty()
            || !self.surfel_state.view_lods.is_empty()
            || self.brick_shatter_cache.is_some()
            || frame.shatter_amount != 0.
            || frame.staging.is_some()
            || frame
                .pixel_upscale_override
                .is_some_and(|u| u.max(1) != self.pixel_upscale)
            || self.has_pending_view_effects()
            || self.overlay_dirty_rect.is_some()
            || !frame.speech_bubbles.is_empty()
            || !frame.emotion_bursts.is_empty()
        {
            return false;
        }
        // Card and layer particles are rebuilt from each snapshot. Only the
        // native effect timeline needs poses at intermediate times for trails.
        self.advance_unpresented_effects(frame.time_ms, actors);
        true
    }

    /// Persistent emitters own simulation data on the GPU. A cross-form morph
    /// also advances outside the scene clock. Replay those on a separate stage.
    pub fn can_preview(&self, frame: &SimFrameSnapshot) -> bool {
        self.persistent.is_none()
            && frame.particle_emitter.is_none()
            && frame.particle_bursts.is_empty()
            && !self.is_cross_form_morph_active()
    }

    /// Draw one evaluated view with its authored effects and normal alpha
    /// handling. Leave playback history and the last committed hit frame intact.
    /// Pass poses from the same camera evaluation as the supplied frame.
    pub fn preview_to_view(
        &mut self,
        bundle: &VoxletWorldBundle,
        frame: &SimFrameSnapshot,
        actors: &[ActorPose],
        output: &wgpu::TextureView,
        size: [u32; 2],
    ) -> Result<RenderStats, GpuError> {
        if !self.can_preview(frame) {
            return Err(GpuError::Inspection(
                "preview requires replay for persistent particles or a cross-form morph",
            ));
        }
        let [width, height] = size;
        let upscale = self.pixel_upscale;
        let scale = frame.pixel_upscale_override.unwrap_or(upscale).max(1);
        let dimensions = Self::view_size(scale, width, height);
        let reuse = scale == upscale
            && self
                .targets
                .as_ref()
                .is_some_and(|t| (t.width, t.height) == dimensions);
        // A different virtual resolution must not change the next transition's
        // viewport budget or pair the old overlay with a new dirty rectangle.
        let targets = (!reuse).then(|| {
            (
                self.targets.take(),
                mem::take(&mut self.overlay_rgba_buf),
                self.overlay_dirty_rect.take(),
            )
        });

        let layers = self.submitted_layers.take();
        let last_render = self.last_render;
        let lods = self.surfel_state.view_lods.clone();
        let effects = self.view_effects.take();
        let submitted_post = mem::take(&mut self.submitted_post);
        self.view_effects = effects.as_ref().map(ViewEffects::for_preview);
        // Sampling can expire a clip and append to a trail. Run those writes
        // against a copy, leaving queued commands and trail positions untouched.
        let timeline = self.timeline.clone();
        let timeline = mem::replace(&mut self.timeline, timeline);
        self.prepare_effects(bundle, frame, actors, size);
        let stats = self.with_preserved_shatter(frame, true, |gpu| {
            gpu.render_to_view(bundle, frame, output, width, height)
        });

        self.timeline = timeline;
        self.view_effects = effects;
        self.submitted_post = submitted_post;
        self.surfel_state.view_lods = lods;
        self.submitted_layers = layers;
        self.last_render = last_render;
        self.pixel_upscale = upscale;
        if let Some((targets, overlay, dirty)) = targets {
            self.targets = targets;
            self.overlay_rgba_buf = overlay;
            self.overlay_dirty_rect = dirty;
        }
        Ok(stats)
    }
}
