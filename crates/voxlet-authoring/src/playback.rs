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
mod sampling;
pub use motion::{MotionGoal, MotionReport, Sample};
pub use particle::Particle;
pub(crate) use sampling::Schedule;
pub use sampling::{SampleOrigin, SampleTime};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    expected: std::collections::BTreeMap<String, String>,
}

impl Replay {
    /// Maximum absolute inspection time at the fixed 50 ms replay step.
    pub const MAX_TIME_MS: u32 = u16::MAX as u32 * 50;

    pub fn new(bundle: &VoxletWorldBundle) -> Self {
        Self {
            sim: VoxletSimulation::new(bundle.clone()),
            expected: Default::default(),
        }
    }
    pub fn play(&mut self, actor: &str, action: &str) -> Result<(), String> {
        self.sim.start_observation(actor, action)?;
        self.expected.insert(actor.to_owned(), action.to_owned());
        Ok(())
    }
    pub fn at(&mut self, time_ms: u32) -> Result<ObservedFrame, String> {
        // A single request cannot ask an untrusted asset to replay billions of ticks.
        if time_ms > Self::MAX_TIME_MS {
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
        let frame = self.sim.step_observed(rest as f32);
        for (actor, action) in &self.expected {
            let pose = frame.actor(actor)?;
            if pose.transitioning
                || !self
                    .sim
                    .matches_action(pose, action, frame.frame.camera.yaw_rad)
            {
                return Err(format!("{actor} at {time_ms} ms: expected {action}, requested {}, resolved {:?}, transition {}", pose.requested, pose.resolved, pose.transitioning));
            }
        }
        Ok(frame)
    }

    /// Derive the draws and actor poses for a screen query without advancing
    /// playback. World-space checks keep the original camera-independent frame.
    pub fn screen_view(
        &self,
        base: &ObservedFrame,
        camera: voxlet_sim::CameraState,
    ) -> ObservedFrame {
        let view = self.sim.evaluate_view(
            base,
            &voxlet_sim::ViewSpec {
                view_id: base.frame.view_id.clone(),
                camera,
                camera_version: base.frame.camera_version,
                parallax_strength: base.frame.parallax_strength,
                lod_bias: base.frame.surfel_lod_bias,
            },
        );
        ObservedFrame {
            frame: view.frame,
            actors: view.actors,
        }
    }

    pub fn at_view(&mut self, time_ms: u32) -> Result<ObservedFrame, String> {
        let base = self.at(time_ms)?;
        Ok(self.screen_view(&base, base.frame.camera))
    }

    /// Replay a complete recording from the bundle's starting state. Commit
    /// the result only after every event validates so a failed scrub can retry.
    pub fn replay_inputs_to(
        &mut self,
        target_ms: u32,
        events: &[RecordedInputEvent],
    ) -> Result<ObservedFrame, String> {
        let base = self.replay_world_inputs_to(target_ms, events)?;
        Ok(self.screen_view(&base, base.frame.camera))
    }

    /// World markers must use the physical pose before view-relative corrections.
    pub(crate) fn replay_world_inputs_to(
        &mut self,
        target_ms: u32,
        events: &[RecordedInputEvent],
    ) -> Result<ObservedFrame, String> {
        use voxlet_sim::packet::HostPacket;
        let mut next = Self::new(&self.sim.bundle);
        let mut sorted: Vec<_> = events.iter().filter(|e| e.time_ms <= target_ms).collect();
        sorted.sort_by_key(|e| (e.time_ms, e.seq));
        if sorted
            .windows(2)
            .any(|p| (p[0].time_ms, p[0].seq) == (p[1].time_ms, p[1].seq))
        {
            return Err("duplicate recording event time and sequence".into());
        }
        for ev in sorted {
            if u64::from(ev.time_ms) > next.sim.time_ms {
                next.at(ev.time_ms)?;
            }
            match &ev.kind {
                RecordedInputKind::SetParam {
                    actor_id,
                    name,
                    value,
                } => {
                    next.sim.try_apply_packet(HostPacket::SetAgentParam {
                        actor_id: actor_id.clone(),
                        name: name.clone(),
                        value: *value,
                    })?;
                }
                RecordedInputKind::ClearParam { actor_id, name } => {
                    next.sim.try_apply_packet(HostPacket::ClearAgentParam {
                        actor_id: actor_id.clone(),
                        name: name.clone(),
                    })?;
                }
                RecordedInputKind::PlayClip { actor_id, clip_id } => {
                    next.play(actor_id, clip_id)?
                }
                RecordedInputKind::SeekClip {
                    actor_id,
                    clip_id,
                    time_ms,
                } => {
                    next.sim.seek_actor_time_ms(actor_id, clip_id, *time_ms)?;
                    next.expected.insert(actor_id.clone(), clip_id.clone());
                }
                RecordedInputKind::CameraView {
                    target,
                    yaw_rad,
                    pitch_rad,
                    ortho_height_voxels,
                } => {
                    next.sim.try_apply_packet(HostPacket::SetCamera {
                        target: *target,
                        yaw_rad: *yaw_rad,
                        pitch_rad: *pitch_rad,
                        ortho_height_voxels: *ortho_height_voxels,
                    })?;
                }
            }
        }
        let result = next.at(target_ms)?;
        *self = next;
        Ok(result)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedInputEvent {
    pub time_ms: u32,
    pub seq: u64,
    pub kind: RecordedInputKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedInputKind {
    SetParam {
        actor_id: String,
        name: String,
        value: f32,
    },
    ClearParam {
        actor_id: String,
        name: String,
    },
    PlayClip {
        actor_id: String,
        clip_id: String,
    },
    SeekClip {
        actor_id: String,
        clip_id: String,
        time_ms: u64,
    },
    CameraView {
        target: [f32; 3],
        yaw_rad: f32,
        pitch_rad: f32,
        ortho_height_voxels: f32,
    },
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

pub(crate) struct PixelFrame<'a> {
    pub index: usize,
    pub map: &'a FrameMap,
    pub pixels: DecodedPixels,
}

impl PixelFrame<'_> {
    pub fn locate(&self, marker: &Marker) -> Result<Location, String> {
        if marker.particle.is_some() {
            return Err("a particle marker requires a surface".into());
        }
        let part = &marker.part;
        let pixels = &self.pixels;
        let map = self.map;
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
            frame: Some(self.index),
            image_id: Some(map.image_id.clone()),
            bound_particles: None,
            influences: None,
            units: "canvas_px",
            basis,
        })
    }

    /// Four-connected boundary on the decoded drawing. An alpha contribution
    /// below the display cutoff cannot establish contact on its own.
    pub(crate) fn contact(&self, a: &str, b: &str) -> Result<Option<[[u16; 2]; 2]>, String> {
        if a == b {
            return Err("contact needs two different parts".into());
        }
        let cells = |part: &str| {
            self.map
                .parts
                .get(part)
                .map(|r| self.pixels.visible_cells(&r.runs))
                .ok_or_else(|| format!("missing layer {part}"))
        };
        let target = cells(b)?.collect::<std::collections::BTreeSet<_>>();
        for (x, y) in cells(a)? {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                if let (Some(u), Some(v)) = (x.checked_add_signed(dx), y.checked_add_signed(dy)) {
                    if target.contains(&(u, v)) {
                        return Ok(Some([[x, y], [u, v]]));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Compare actual displayed colors at the part's old and new visible cells.
    /// Motion elsewhere in the picture cannot count as motion of this part.
    fn changed(&self, other: &Self, part: &str) -> Result<bool, String> {
        if self.pixels.width != other.pixels.width
            || self.pixels.rgba.len() != other.pixels.rgba.len()
        {
            return Err("pixel dimensions changed during playback".into());
        }
        let differs = |x: u16, y: u16| {
            let i = (usize::from(y) * self.pixels.width + usize::from(x)) * 4;
            self.pixels.rgba[i..i + 4] != other.pixels.rgba[i..i + 4]
        };
        Ok([self, other].iter().any(|f| {
            f.pixels
                .visible_cells(&f.map.parts[part].runs)
                .any(|(x, y)| differs(x, y))
        }))
    }
}

pub(crate) fn pixel_key(frame: &ObservedFrame, pose: &ActorPose) -> Result<(usize, usize), String> {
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
    Ok((instance.card_index as usize, fi))
}
pub(crate) fn pixel_frame<'a>(
    world: &VoxletWorldBundle,
    frames: &'a [FrameMap],
    frame: &ObservedFrame,
    pose: &ActorPose,
) -> Result<PixelFrame<'a>, String> {
    let (card_index, fi) = pixel_key(frame, pose)?;
    let map = frames.get(fi).ok_or("missing visible frame map")?;
    let card = world.cards.get(card_index).ok_or("missing card")?;
    let pixels = card
        .decode_true_color_frame_rgba(fi)
        .ok_or("missing visible frame")?;
    if format!("{:016x}", fnv1a_64(&pixels)) != map.image_id {
        return Err("visible image differs from the ownership map".into());
    }
    Ok(PixelFrame {
        index: fi,
        map,
        pixels: DecodedPixels {
            width: card.width.into(),
            rgba: pixels,
        },
    })
}

/// A live drawing's joint is already in source pixels. Its evaluated bone
/// supplies the canvas scale and orientation exactly once, for both
/// inspection and physical interactions.
pub(crate) fn live_marker(
    rigs: &[voxlet_format::RigTemplate],
    rig_id: &str,
    canvas: [u16; 2],
    part: &str,
    anchor: Option<&str>,
) -> Result<(usize, Vec3), String> {
    let rig = rigs
        .iter()
        .find(|r| r.id == rig_id)
        .ok_or("missing actor rig")?;
    let index = rig
        .bones
        .iter()
        .position(|b| b.id == part)
        .ok_or_else(|| format!("missing layer {part}"))?;
    let drawing = rig
        .extensions
        .as_ref()
        .and_then(|e| e.live_layers.as_ref())
        .ok_or("missing live drawing")?;
    if drawing.canvas != canvas {
        return Err("live drawing and source map have different canvases".into());
    }
    let layer = drawing
        .layers
        .iter()
        .find(|l| usize::from(l.bone_index) == index)
        .ok_or("missing live drawing")?;
    let point = match anchor {
        Some(id) => *layer
            .anchors
            .get(id)
            .ok_or_else(|| format!("missing anchor {part}/{id}"))?,
        None => layer.pivot,
    };
    Ok((
        index,
        (Vec2::from(point) - Vec2::from(layer.pivot)).extend(0.),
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
    if marker.particle.is_some() && marker.anchor.is_some() {
        return Err("a particle marker requires a surface and excludes an anchor".into());
    }
    match source {
        SourceMap::Pixels { frames } => pixel_frame(world, frames, frame, pose)?.locate(marker),
        SourceMap::LiveLayers { canvas, .. } => {
            if marker.particle.is_some() {
                return Err("a particle marker requires a surface".into());
            }
            let (index, offset) = live_marker(
                &world.rigs,
                &pose.rig_id,
                *canvas,
                part,
                marker.anchor.as_deref(),
            )?;
            let basis = *pose.bones.get(index).ok_or("missing evaluated pose")?;
            Ok(Location {
                position: basis.transform_point3(offset).to_array(),
                visible_pixels: None,
                frame: None,
                image_id: None,
                bound_particles: None,
                influences: None,
                units: "world",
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
