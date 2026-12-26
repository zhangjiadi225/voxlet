//! A comparison owns one draw plan for both images. No budget, hysteresis
//! or compute fallback decisions are repeated after removing the target.
use crate::{GpuError, RenderStats, VoxletGpuRenderer};
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::{observation::ActorPose, SimFrameSnapshot};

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
    Capture(&'a mut Vec<SurfelAllocation>),
    Reference {
        plan: Vec<SurfelAllocation>,
        actor: &'a ActorPose,
        part: Option<u32>,
    },
}

impl VoxletGpuRenderer {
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
