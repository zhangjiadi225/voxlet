//! Isolated replay of encoded artifacts. Resolve markers from the exact card or
//! bone selected for this actor, at this time, in the actual draw snapshot.
use glam::{Affine2, Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use voxlet_compiler::entity::{Product, SourceMap};
use voxlet_compiler::pipelines::sprite::parts::FrameMap;
use voxlet_format::{fnv1a_64, VoxletWorldBundle};
use voxlet_sim::{
    observation::{ActorPose, ObservedFrame},
    VoxletSimulation,
};

mod motion;
pub use motion::{MotionGoal, MotionReport, Sample};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub part: String,
    /// Omission selects the part pivot.
    #[serde(default)]
    pub anchor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Location {
    pub position: [f32; 3],
    pub visible_pixels: Option<u32>,
    pub frame: Option<usize>,
    pub image_id: Option<String>,
    pub bound_particles: Option<usize>,
    pub units: &'static str,
    #[serde(skip)]
    basis: Mat4,
}

impl Location {
    fn actor_position(&self, pose: &ActorPose) -> Vec3 {
        let p = Vec3::from(self.position);
        if self.frame.is_some() {
            p
        } else {
            pose.root.inverse().transform_point3(p)
        }
    }

    /// Position relative to another named anchor and expressed in its local axes.
    /// Global translation, rotation and actor scale cannot count as limb motion.
    pub fn relative_to(&self, other: &Location) -> Vec3 {
        other
            .basis
            .inverse()
            .transform_vector3(Vec3::from(self.position) - Vec3::from(other.position))
    }
}

pub struct Replay {
    pub sim: VoxletSimulation,
}

impl Replay {
    pub fn new(bundle: &VoxletWorldBundle) -> Self {
        Self {
            sim: VoxletSimulation::new(bundle.clone()),
        }
    }
    pub fn play(&mut self, actor: &str, action: &str) -> Result<(), String> {
        self.sim.start_observation(actor, action)
    }
    pub fn at(&mut self, time_ms: u32) -> Result<ObservedFrame, String> {
        // A single request cannot ask an untrusted asset to replay billions of ticks.
        if time_ms > u32::from(u16::MAX) * 50 {
            return Err("replay exceeds the 65535-step inspection window".into());
        }
        let delta = u64::from(time_ms)
            .checked_sub(self.sim.time_ms)
            .ok_or("replay times must be nondecreasing")?;
        if self.sim.paused || self.sim.time_scale != 1. {
            return Err("replay needs an unpaused 1x clock".into());
        }
        // Use the same fixed time steps as reset_and_seek. The last step captures
        // draw ownership directly, without evaluating a second time or draining events.
        let mut rest = delta;
        while rest > 50 {
            self.sim.step(50.);
            rest -= 50;
        }
        Ok(self.sim.step_observed(rest as f32))
    }
}

pub(crate) fn pixel_frame<'a>(
    world: &VoxletWorldBundle,
    frames: &'a [FrameMap],
    frame: &ObservedFrame,
    pose: &ActorPose,
) -> Result<(usize, &'a FrameMap, Vec<u8>), String> {
    let cards = frame
        .frame
        .card_instances
        .get(pose.cards.clone())
        .ok_or("invalid card draw range")?;
    let [instance] = cards else {
        return Err("expected one articulated card".into());
    };
    let fi = if instance.frame_index == instance.prev_frame_index || instance.frame_blend >= 1.0 {
        instance.frame_index
    } else if instance.frame_blend <= 0.0 {
        instance.prev_frame_index
    } else {
        return Err("blended frame needs per-pixel attribution".into());
    } as usize;
    let map = frames.get(fi).ok_or("missing visible frame map")?;
    let card = world
        .cards
        .get(instance.card_index as usize)
        .ok_or("missing card")?;
    let pixels = card
        .decode_true_color_frame_rgba(fi)
        .ok_or("missing visible frame")?;
    if format!("{:016x}", fnv1a_64(&pixels)) != map.image_id {
        return Err("visible image differs from the ownership map".into());
    }
    Ok((fi, map, pixels))
}

pub fn locate(
    world: &VoxletWorldBundle,
    source: &SourceMap,
    frame: &ObservedFrame,
    pose: &ActorPose,
    marker: &Marker,
) -> Result<Location, String> {
    let part = &marker.part;
    match source {
        SourceMap::Pixels { frames } => {
            let (fi, map, _) = pixel_frame(world, frames, frame, pose)?;
            let region = map
                .parts
                .get(part)
                .ok_or_else(|| format!("missing layer {part}"))?;
            let xy = match &marker.anchor {
                Some(id) => region
                    .anchors
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("missing anchor {part}/{id}"))?,
                None => region.pivot,
            };
            let mat = Affine2::from_cols_array(&region.transform);
            let axis = |v: Vec2| mat.transform_vector2(v).extend(0.).extend(0.);
            let basis = Mat4::from_cols(
                axis(Vec2::X),
                axis(Vec2::Y),
                Vec3::Z.extend(0.),
                Vec3::ZERO.extend(1.),
            );
            Ok(Location {
                position: [xy[0], xy[1], 0.],
                visible_pixels: Some(region.visible),
                frame: Some(fi),
                image_id: Some(map.image_id.clone()),
                bound_particles: None,
                units: "canvas_px",
                basis,
            })
        }
        SourceMap::Surface { parts } => {
            let info = parts
                .get(part)
                .ok_or_else(|| format!("missing particle part {part}"))?;
            let rig = world
                .rigs
                .iter()
                .find(|r| r.id == pose.rig_id)
                .ok_or("missing evaluated rig")?;
            let i = rig
                .bones
                .iter()
                .position(|b| b.id == *part)
                .ok_or("missing bone")?;
            let bone = *pose.bones.get(i).ok_or("missing evaluated pose")?;
            let local = match &marker.anchor {
                Some(id) => info
                    .anchors
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("missing anchor {part}/{id}"))?,
                None => [0.; 3],
            };
            let mut count = 0;
            if let Some(id) = &info.surfel_id {
                let draws = frame
                    .frame
                    .surfel_instances
                    .get(pose.surfels.clone())
                    .ok_or("invalid draw range")?;
                let inst = draws
                    .iter()
                    .find(|i| {
                        world
                            .surfels
                            .get(i.surfel_index as usize)
                            .is_some_and(|s| s.id == *id)
                    })
                    .ok_or_else(|| format!("{part}: no particle draw"))?;
                let asset = &world.surfels[inst.surfel_index as usize];
                if inst.actor_index as usize != pose.actor_index
                    || asset.point_count() != info.points.len()
                {
                    return Err("mismatched instance or point count".into());
                }
                if !inst.is_skinned {
                    let m = frame
                        .frame
                        .surfel_skin_matrices
                        .get(inst.matrix_offset as usize)
                        .ok_or("missing particle matrix")?;
                    if *m != voxlet_sim::mat4_to_affine3x4(bone) {
                        return Err(format!("{part}: wrong rigid binding"));
                    }
                }
                count = asset.point_count();
            }
            let pos = bone.transform_point3(Vec3::from(local));
            if !pos.is_finite() || !bone.inverse().is_finite() {
                return Err("singular or invalid pose".into());
            }
            Ok(Location {
                position: pos.to_array(),
                visible_pixels: None,
                frame: None,
                image_id: None,
                bound_particles: Some(count),
                units: "world",
                basis: bone,
            })
        }
    }
}

/// Load and play just the requested instance. The caller's live world is immutable.
pub fn observe(
    product: &Product,
    actor: &str,
    action: &str,
    times: &[u32],
    marker: &Marker,
) -> Result<Vec<Location>, String> {
    let mut replay = Replay::new(&product.bundle);
    replay.play(actor, action)?;
    times
        .iter()
        .map(|&t| {
            let frame = replay.at(t)?;
            locate(
                &replay.sim.bundle,
                &product.locations,
                &frame,
                frame.actor(actor)?,
                marker,
            )
        })
        .collect()
}
