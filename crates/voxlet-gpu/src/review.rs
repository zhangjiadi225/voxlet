//! A comparison owns one draw plan for both images. No budget, hysteresis
//! or compute fallback decisions are repeated after removing the target.
use crate::{GpuError, RenderStats, VoxletGpuRenderer};
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::{observation::ActorPose, EvaluatedViewFrame, SimFrameSnapshot};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfelAllocation {
    /// Index into the evaluated snapshot, stable for both passes.
    pub index: usize,
    pub desired: u32,
    pub count: u32,
    /// [retained prefix length, exclusive refinement end] for a partial tier.
    pub sample_interval: Option<[u32; 2]>,
    pub radius_mul: f32,
    pub point_list: bool,
    pub compute: bool,
}

pub struct InspectedFrame {
    pub rgba: Vec<u8>,
    pub stats: RenderStats,
    pub budget: u32,
    pub allocations: Vec<SurfelAllocation>,
    pub reference: Option<(Vec<u8>, RenderStats)>,
}

pub(crate) enum DrawPass<'a> {
    Playback,
    /// Same streaming policy as playback, with straight alpha for the video sink.
    #[cfg(not(target_arch = "wasm32"))]
    Video,
    OrderedReadback,
    Observation {
        live: bool,
        upscale: u32,
        poses: Option<&'a [ActorPose]>,
    },
    Capture(&'a mut Vec<SurfelAllocation>),
    Reference {
        plan: Vec<SurfelAllocation>,
        actor: &'a ActorPose,
        part: Option<u32>,
    },
}

impl VoxletGpuRenderer {
    /// Read a frame without advancing emitters or updating per-view LOD history.
    /// Only a live observation may display particles already simulated on this GPU.
    /// Independent replays must not borrow transient effects from the live scene.
    /// For an alternate camera use `render_view_observation` to rebind actor effects.
    pub fn render_observation(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        size: [u32; 2],
        upscale: u32,
        live: bool,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        self.observe(bundle, snapshot, None, size, upscale, live)
    }

    /// Read an evaluated camera view, using its own poses for live actor presets.
    pub fn render_view_observation(
        &mut self,
        bundle: &VoxletWorldBundle,
        view: &EvaluatedViewFrame,
        size: [u32; 2],
        upscale: u32,
        live: bool,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        self.observe(bundle, &view.frame, Some(&view.actors), size, upscale, live)
    }

    fn observe(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        poses: Option<&[ActorPose]>,
        [w, h]: [u32; 2],
        upscale: u32,
        live: bool,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        if !live && (self.surfel_state.surfel_morph.is_some() || self.cross_form_morph.is_some()) {
            return Err(GpuError::Inspection("cannot replay a live GPU morph"));
        }
        self.with_preserved_shatter(snapshot, live, |gpu| {
            gpu.read_frame(
                bundle,
                snapshot,
                w,
                h,
                DrawPass::Observation {
                    live,
                    upscale,
                    poses,
                },
            )
        })
    }

    pub(super) fn with_preserved_shatter<T>(
        &mut self,
        snapshot: &SimFrameSnapshot,
        live: bool,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous_shatter = self.brick_shatter_cache;
        // A shatter freezes the brick positions at its start. A different
        // observation must not overwrite those positions in the shared buffer.
        let previous_buffer = previous_shatter
            .filter(|cache| snapshot.shatter_amount > 0.001 && (!live || !cache.matches(snapshot)))
            .map(|_| {
                self.brick_shatter_cache = None;
                (
                    self.particle_morph_buf.clone(),
                    std::mem::take(&mut self.particle_morph_cap),
                )
            });
        let result = draw(self);
        self.brick_shatter_cache = previous_shatter;
        if let Some((buffer, capacity)) = previous_buffer {
            self.particle_morph_buf = buffer;
            self.particle_morph_cap = capacity;
        }
        result
    }

    /// Review a static observation with optional actor or particle-part omission.
    /// Use a dedicated renderer so no live simulation state is advanced.
    pub fn inspect_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        [w, h]: [u32; 2],
        omit: Option<(&ActorPose, Option<u32>)>,
    ) -> Result<InspectedFrame, GpuError> {
        if self.surfel_state.surfel_morph.is_some()
            || self.cross_form_morph.is_some()
            || self.persistent.is_some()
        {
            return Err(GpuError::Inspection(
                "requires a replay without transient emitters or morphs",
            ));
        }
        let mut allocations = Vec::new();
        let (rgba, stats) =
            self.read_frame(bundle, snapshot, w, h, DrawPass::Capture(&mut allocations))?;
        let reference = if let Some((actor, part)) = omit {
            let plan: Vec<_> = allocations
                .iter()
                .copied()
                .filter(|a| {
                    !actor.surfels.contains(&a.index)
                        || part
                            .is_some_and(|i| i != snapshot.surfel_instances[a.index].surfel_index)
                })
                .collect();
            if plan.len() == allocations.len() && (part.is_some() || actor.cards.is_empty()) {
                return Err(GpuError::Inspection(
                    "no planned target draw in this pose and view",
                ));
            }
            Some(self.read_frame(
                bundle,
                snapshot,
                w,
                h,
                DrawPass::Reference { plan, actor, part },
            )?)
        } else {
            None
        };
        Ok(InspectedFrame {
            rgba,
            stats,
            allocations,
            reference,
            budget: self.surfel_state.max_points_per_frame,
        })
    }
}
