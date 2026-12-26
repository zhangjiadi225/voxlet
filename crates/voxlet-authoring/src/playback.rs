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
pub(crate) mod particle;
pub use motion::{MotionGoal, MotionReport, Sample};
pub use particle::Particle;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub part: String,
    /// Omission selects the part pivot.
    #[serde(default)]
    pub anchor: Option<String>,
    /// Choose a decoded point instead of the pivot or a rigid bone anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle: Option<Particle>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Location {
    pub position: [f32; 3],
    pub visible_pixels: Option<u32>,
    pub frame: Option<usize>,
    pub image_id: Option<String>,
    pub bound_particles: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub influences: Option<std::collections::BTreeMap<String, f32>>,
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

/// Source contributors survive editing even below the card shader's alpha cutoff.
pub(crate) struct DecodedPixels {
    width: usize,
    rgba: Vec<u8>,
}
impl DecodedPixels {
    pub fn opaque(&self, x: usize, y: usize) -> bool {
        x < self.width
            && y < self.rgba.len() / 4 / self.width
            && self.rgba[(y * self.width + x) * 4 + 3] >= 128
    }

    pub fn visible_cells<'a>(
        &'a self,
        runs: &'a [[u16; 3]],
    ) -> impl Iterator<Item = (u16, u16)> + 'a {
        runs.iter()
            .flat_map(|&[y, start, end]| (start..end).map(move |x| (x, y)))
            .filter(|&(x, y)| self.opaque(x.into(), y.into()))
    }
}

pub(crate) fn pixel_frame<'a>(
    world: &VoxletWorldBundle,
    frames: &'a [FrameMap],
    frame: &ObservedFrame,
    pose: &ActorPose,
) -> Result<(usize, &'a FrameMap, DecodedPixels), String> {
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
    Ok((
        fi,
        map,
        DecodedPixels {
            width: card.width.into(),
            rgba: pixels,
        },
    ))
}

pub fn locate(
    world: &VoxletWorldBundle,
    source: &SourceMap,
    frame: &ObservedFrame,
    pose: &ActorPose,
    marker: &Marker,
) -> Result<Location, String> {
    let part = &marker.part;
    if marker.particle.is_some()
        && (marker.anchor.is_some() || matches!(source, SourceMap::Pixels { .. }))
    {
        return Err("a particle marker requires a surface and excludes an anchor".into());
    }
    match source {
        SourceMap::Pixels { frames } => {
            let (fi, map, pixels) = pixel_frame(world, frames, frame, pose)?;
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
                visible_pixels: Some(pixels.visible_cells(&region.runs).count() as u32),
                frame: Some(fi),
                image_id: Some(map.image_id.clone()),
                bound_particles: None,
                influences: None,
                units: "canvas_px",
                basis,
            })
        }
        SourceMap::Surface { parts } => {
            let info = parts
                .get(part)
                .ok_or_else(|| format!("missing particle part {part}"))?;
            particle::locate(world, info, frame, pose, marker)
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
