//! Absolute scene-time clips. Sampling reads the same frame as the geometry pass.
//! The sole historical input is a bounded sequence of world-space trail positions.
use super::field;
use super::geometry::{Canvas, Paint, Trail};
use super::post::{ColorGrade, LightField, LightSample, PostState};
use super::STRIDE;
use crate::types::CameraUniformGpu;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use voxlet_format::{ParticleMotion, VoxletWorldBundle};
use voxlet_sim::observation::ActorPose;
use voxlet_sim::ActorParticleFrame;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum EffectCommand {
    /// Grade the composed image. Explicit null restores the identity grade.
    Grade {
        #[serde(deserialize_with = "Option::deserialize")]
        grade: Option<ColorGrade>,
    },
    /// Replace static controls and retire the previous sample. Null removes the field.
    LightField {
        #[serde(deserialize_with = "Option::deserialize")]
        field: Option<Box<LightField>>,
    },
    /// A complete sample in the host's current score, retained until replaced.
    LightSample {
        sample: Box<LightSample>,
    },
    /// Absolute start time in the current clock. Reusing an ID restarts the entire clip.
    Play {
        id: String,
        start_ms: u64,
        tracks: Vec<EffectTrack>,
    },
    Cancel {
        id: String,
    },
    /// Use an external timeline, or explicit null to follow the simulation again.
    Clock {
        #[serde(deserialize_with = "Option::deserialize")]
        time_ms: Option<u64>,
    },
    /// Cancel all clips and resume the simulation clock.
    Clear {},
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum EffectAnchor {
    World {
        world: [f32; 3],
    },
    Actor {
        actor: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        bone: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        socket: Option<String>,
        /// Offset from the selected point along the actor's scaled local axes.
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<[f32; 3]>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EffectTrack {
    #[serde(default)]
    pub delay_ms: u32,
    pub duration_ms: u32,
    pub at: EffectAnchor,
    /// Packed sRGB, 0xRRGGBB.
    pub color: u32,
    #[serde(default = "opaque")]
    pub alpha: f32,
    /// Normally the depth of the projected anchor. Zero brings the effect to the front.
    pub depth: Option<f32>,
    #[serde(default)]
    pub fade_in_ms: u32,
    #[serde(default)]
    pub fade_out_ms: u32,
    pub effect: EffectKind,
}

fn once() -> u32 {
    1
}

fn opaque() -> f32 {
    1.0
}

fn overhead_light() -> [f32; 3] {
    [0.0, 0.0, -1.0]
}

fn shadow_falloff() -> f32 {
    1.5
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum EffectKind {
    /// Drive the actor's existing particle preset and optionally light its anchor.
    /// The evaluated source retains its own material and particle colours.
    Preset {
        motion: ParticleMotion,
        #[serde(default)]
        from: f32,
        #[serde(default = "opaque")]
        to: f32,
        #[serde(default = "once")]
        cycles: u32,
        #[serde(default)]
        ease: field::Ease,
        #[serde(default)]
        glow: f32,
    },
    Field(Box<field::ParticleField>),
    /// Elliptical footprint projected along a downward light ray onto a
    /// horizontal plane. Dimensions are world units, including caster height.
    Shadow {
        width: f32,
        length: Option<f32>,
        #[serde(default)]
        height: f32,
        #[serde(default = "overhead_light")]
        light: [f32; 3],
        ground_z: Option<f32>,
        #[serde(default = "shadow_falloff")]
        falloff: f32,
    },
    Glow {
        radius: f32,
    },
    Beam {
        to: EffectAnchor,
        width: f32,
        #[serde(default)]
        glow: f32,
    },
    Trail {
        width: f32,
        history_ms: u32,
        /// Discard the previous samples after a teleport in world units.
        break_distance: Option<f32>,
    },
    Burst {
        count: u32,
        radius: f32,
        width: f32,
        #[serde(default)]
        seed: u32,
    },
    Shockwave {
        radius: f32,
        width: f32,
    },
}

#[derive(Clone)]
enum Joint {
    Root,
    Bone(usize),
    Socket(usize),
}

#[derive(Clone)]
enum Binding {
    World(Vec3),
    Attachment {
        actor: String,
        rig: String,
        joint: Joint,
        offset: Vec3,
    },
}

type Poses<'a> = HashMap<&'a str, &'a ActorPose>;

impl EffectAnchor {
    fn bind(&self, bundle: &VoxletWorldBundle) -> Result<Binding, String> {
        match self {
            Self::World { world } => {
                let p = Vec3::from_array(*world);
                if !p.is_finite() {
                    return Err("world anchor must be finite".into());
                }
                Ok(Binding::World(p))
            }
            Self::Actor {
                actor,
                bone,
                socket,
                offset,
            } => {
                let offset = Vec3::from_array(offset.unwrap_or_default());
                if !offset.is_finite() {
                    return Err("actor anchor offset must be finite".into());
                }
                let spec = bundle
                    .actors
                    .iter()
                    .find(|a| a.id == *actor)
                    .ok_or_else(|| format!("unknown effect actor: {actor}"))?;
                let rig = bundle
                    .rigs
                    .iter()
                    .find(|r| r.id == spec.rig_id)
                    .ok_or_else(|| format!("unknown rig for effect actor: {actor}"))?;
                let joint = match (bone, socket) {
                    (None, None) => Joint::Root,
                    (Some(name), None) => Joint::Bone(
                        rig.bones
                            .iter()
                            .position(|b| b.id == *name)
                            .ok_or_else(|| format!("unknown bone {name} on {actor}"))?,
                    ),
                    (None, Some(name)) => Joint::Socket(
                        rig.sockets
                            .iter()
                            .position(|s| s.id == *name)
                            .ok_or_else(|| format!("unknown socket {name} on {actor}"))?,
                    ),
                    _ => return Err("an anchor cannot select both a bone and a socket".into()),
                };
                Ok(Binding::Attachment {
                    actor: actor.clone(),
                    rig: rig.id.clone(),
                    joint,
                    offset,
                })
            }
        }
    }
}

impl Binding {
    fn uses(&self, id: &str) -> bool {
        matches!(self, Self::Attachment { actor, .. } if actor == id)
    }

    fn frame(&self, poses: &Poses<'_>) -> Option<Mat4> {
        let mut frame = match self {
            Self::World(p) => Mat4::from_translation(*p),
            Self::Attachment { actor, joint, .. } => {
                let pose = poses.get(actor.as_str())?;
                match joint {
                    Joint::Root => pose.root,
                    Joint::Bone(i) => *pose.bones.get(*i)?,
                    Joint::Socket(i) => pose.socket_transform(*i)?,
                }
            }
        };
        frame.w_axis = self.position(poses)?.extend(1.);
        frame.is_finite().then_some(frame)
    }

    fn position(&self, poses: &Poses<'_>) -> Option<Vec3> {
        let point = match self {
            Self::World(p) => *p,
            Self::Attachment {
                actor,
                rig,
                joint,
                offset,
            } => {
                let pose = poses.get(actor.as_str()).filter(|p| p.rig_id == *rig)?;
                let anchor = match joint {
                    Joint::Root => pose.root.w_axis.truncate(),
                    Joint::Bone(i) => pose.bones.get(*i)?.w_axis.truncate(),
                    Joint::Socket(i) => pose.socket_transform(*i)?.w_axis.truncate(),
                };
                // The anchor is already world-space. Apply rotation and scale once,
                // using the same actor axes for root, bone and socket attachments.
                anchor + pose.root.transform_vector3(*offset)
            }
        };
        point.is_finite().then_some(point)
    }
}

#[derive(Clone)]
struct Track {
    recipe: EffectTrack,
    origin: Binding,
    endpoint: Option<Binding>,
    trail: Trail,
    cloud: Option<field::Cloud>,
}

impl Track {
    /// Reserve an upper bound on the entire schedule before changing the live instance.
    fn bind(bundle: &VoxletWorldBundle, recipe: EffectTrack) -> Result<(Self, usize), String> {
        let positive = |n: f32| n > 0.0 && n.is_finite();
        if recipe.duration_ms == 0
            || recipe.color > 0xff_ffff
            || !(0.0..=1.0).contains(&recipe.alpha)
            || recipe.depth.is_some_and(|d| !(0.0..=1.0).contains(&d))
            || recipe.fade_in_ms > recipe.duration_ms
            || recipe.fade_out_ms > recipe.duration_ms
        {
            return Err("invalid effect duration, color, alpha, depth or fade".into());
        }
        let mut endpoint = None;
        let mut cloud = None;
        let cost = match &recipe.effect {
            EffectKind::Preset {
                from,
                to,
                cycles,
                glow,
                ..
            } => {
                if !matches!(recipe.at, EffectAnchor::Actor { .. })
                    || !(0.0..=1.).contains(from)
                    || !(0.0..=1.).contains(to)
                    || *cycles == 0
                    || *cycles > recipe.duration_ms
                    || !glow.is_finite()
                    || *glow < 0.
                {
                    return Err(
                        "preset requires an actor, valid phase range, cycles and glow".into(),
                    );
                }
                1
            }
            EffectKind::Field(field) => {
                endpoint = field.to.as_ref().map(|to| to.bind(bundle)).transpose()?;
                cloud = field.bind(bundle, recipe.duration_ms)?;
                field.count as usize
            }
            EffectKind::Shadow {
                width,
                length,
                height,
                light,
                ground_z,
                falloff,
            } => {
                let ray = Vec3::from_array(*light);
                if !ray.is_finite() || ray.z >= 0.0 {
                    return Err("shadow light must be finite and point down (z < 0)".into());
                }
                let projected = (ray.truncate() / -ray.z).length() * *height;
                if !positive(*width)
                    || !length.is_none_or(positive)
                    || *height < 0.0
                    || !(length.unwrap_or(*width) + projected).is_finite()
                    || !ground_z.is_none_or(f32::is_finite)
                    || !falloff.is_finite()
                    || *falloff < 0.0
                {
                    return Err("invalid shadow dimensions, projection, plane or falloff".into());
                }
                1
            }
            EffectKind::Glow { radius } if positive(*radius) => 1,
            EffectKind::Shockwave { radius, width } if positive(*radius) && positive(*width) => 1,
            EffectKind::Beam { to, width, glow }
                if positive(*width) && *glow >= 0.0 && (*width + 2.0 * glow).is_finite() =>
            {
                endpoint = Some(to.bind(bundle)?);
                1 + usize::from(*glow > 0.0)
            }
            EffectKind::Trail {
                width,
                history_ms,
                break_distance,
            } if positive(*width) && *history_ms > 0 && break_distance.is_none_or(positive) => {
                // Integer clock: at most one distinct segment per millisecond.
                (*history_ms).min(recipe.duration_ms) as usize
            }
            EffectKind::Burst {
                count,
                radius,
                width,
                ..
            } if *count > 0 && positive(*radius) && positive(*width) => *count as usize,
            _ => return Err("invalid effect width, radius, count, glow or trail history".into()),
        };
        let origin = recipe.at.bind(bundle)?;
        Ok((
            Self {
                recipe,
                origin,
                endpoint,
                trail: Trail::default(),
                cloud,
            },
            cost,
        ))
    }

    fn sample(
        &mut self,
        elapsed: u64,
        poses: &Poses<'_>,
        canvas: Option<&mut Canvas<'_>>,
        fields: &mut Vec<field::Sample>,
        presets: &mut Vec<ActorParticleFrame>,
    ) {
        let recipe = &self.recipe;
        let duration = u64::from(recipe.duration_ms);
        let Some(age) = elapsed
            .checked_sub(u64::from(recipe.delay_ms))
            .filter(|&a| a < duration)
        else {
            self.trail.clear();
            return;
        };
        let Some(world) = self.origin.position(poses) else {
            self.trail.clear();
            return;
        };
        if let EffectKind::Trail {
            history_ms,
            break_distance,
            ..
        } = &recipe.effect
        {
            self.trail.record(age, world, *history_ms, *break_distance);
        }
        let Some(canvas) = canvas else { return };
        let fade = |t: u64, ms: u32| {
            if ms == 0 {
                1.0
            } else {
                (t as f32 / ms as f32).min(1.0)
            }
        };
        let opacity = fade(age, recipe.fade_in_ms) * fade(duration - age, recipe.fade_out_ms);
        if let EffectKind::Field(field) = &recipe.effect {
            if let (Some(a), Some(b)) = (
                self.origin.frame(poses),
                self.endpoint.as_ref().unwrap_or(&self.origin).frame(poses),
            ) {
                fields.push(field.sample(recipe, &self.cloud, [a, b], age, opacity));
            }
            return;
        }
        if let EffectKind::Preset {
            motion,
            from,
            to,
            cycles,
            ease,
            glow,
        } = recipe.effect
        {
            let EffectAnchor::Actor { actor, .. } = &recipe.at else {
                unreachable!()
            };
            let Some(pose) = poses.get(actor.as_str()) else {
                return;
            };
            let phase = ((age * u64::from(cycles)) % duration) as f32 / duration as f32;
            let u = match ease {
                field::Ease::Linear => phase,
                field::Ease::Smooth => phase * phase * (3. - 2. * phase),
                field::Ease::In => phase * phase,
                field::Ease::Out => phase * (2. - phase),
            };
            let progress = from + (to - from) * u;
            // Last active track owns this actor. A host clock resumes as soon
            // as the track ends. A held endpoint deliberately shows solid art.
            let cue = ActorParticleFrame {
                actor_index: pose.actor_index,
                motion,
                progress,
                cards: pose.cards.clone(),
                layers: pose.layers.clone(),
                bricks: pose.bricks.clone(),
                surfels: pose.surfels.clone(),
            };
            if let Some(entry) = presets
                .iter_mut()
                .find(|p| p.actor_index == pose.actor_index)
            {
                *entry = cue;
            } else {
                presets.push(cue);
            }
            if glow > 0. {
                if let Some(at) = canvas.project(world, recipe.depth) {
                    canvas.glow(
                        at.truncate(),
                        glow,
                        Paint::new(recipe.color, recipe.alpha * opacity, recipe.depth),
                    );
                }
            }
            return;
        }
        let alpha = recipe.alpha * opacity;
        let paint = Paint::new(recipe.color, alpha, recipe.depth);
        if let EffectKind::Trail {
            width, history_ms, ..
        } = &recipe.effect
        {
            self.trail.draw(canvas, *history_ms, *width, paint);
            return;
        }
        if alpha <= 0.0 {
            return;
        }
        if let EffectKind::Shadow {
            width,
            length,
            height,
            light,
            ground_z,
            falloff,
        } = &recipe.effect
        {
            canvas.shadow(
                world,
                [*width, length.unwrap_or(*width), *height],
                Vec3::from_array(*light),
                *ground_z,
                *falloff,
                paint,
            );
            return;
        }
        let Some(at) = canvas.project(world, recipe.depth) else {
            return;
        };
        let progress = age as f32 / duration as f32;
        match &recipe.effect {
            EffectKind::Glow { radius } => canvas.glow(at.truncate(), *radius, paint),
            EffectKind::Shockwave { radius, width } => {
                canvas.shockwave(at.truncate(), *radius, *width, progress, paint)
            }
            EffectKind::Beam { width, glow, .. } => {
                if let Some(to) = self
                    .endpoint
                    .as_ref()
                    .and_then(|joint| joint.position(poses))
                    .and_then(|p| canvas.project(p, recipe.depth))
                {
                    canvas.beam(at, to, *width, *glow, paint);
                }
            }
            EffectKind::Burst {
                count,
                radius,
                width,
                seed,
            } => {
                canvas.burst(
                    at.truncate(),
                    *count,
                    (*radius, *width),
                    *seed,
                    progress,
                    paint,
                );
            }
            EffectKind::Trail { .. }
            | EffectKind::Shadow { .. }
            | EffectKind::Field(_)
            | EffectKind::Preset { .. } => unreachable!(),
        }
    }
}

#[derive(Clone)]
struct Clip {
    id: String,
    start_ms: u64,
    end_ms: u64,
    tracks: Vec<Track>,
    cost: usize,
}

#[derive(Clone, Default)]
pub(crate) struct EffectTimeline {
    pub(crate) post: PostState,
    clips: Vec<Clip>,
    clock_ms: Option<u64>,
    pub(super) fields: Vec<field::Sample>,
    pub(crate) presets: Vec<ActorParticleFrame>,
    pub(super) quads: Vec<[f32; STRIDE]>,
}

impl EffectTimeline {
    pub(super) fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    pub(super) fn forget(&mut self, actor: &str) -> bool {
        let previous = self.clips.len();
        self.clips.retain(|clip| {
            !clip
                .tracks
                .iter()
                .any(|t| t.origin.uses(actor) || t.endpoint.as_ref().is_some_and(|e| e.uses(actor)))
        });
        self.clips.len() != previous
    }

    pub(super) fn apply(
        &mut self,
        bundle: &VoxletWorldBundle,
        command: EffectCommand,
        budget: usize,
    ) -> Result<(), String> {
        match command {
            EffectCommand::Grade { grade } => {
                let grade = grade.unwrap_or_default();
                grade.check()?;
                self.post.grade = grade;
            }
            EffectCommand::LightField { field } => {
                if let Some(field) = &field {
                    field.check()?;
                }
                self.post.field = field.map(Into::into);
                self.post.sample = None;
            }
            EffectCommand::LightSample { sample } => {
                let field = self
                    .post
                    .field
                    .as_deref()
                    .ok_or("no light field installed")?;
                sample.check(Some(field))?;
                self.post.sample = Some(sample.into());
            }
            EffectCommand::Clock { time_ms } => self.clock_ms = time_ms,
            EffectCommand::Clear {} => *self = Self::default(),
            EffectCommand::Cancel { id } => {
                let index = self
                    .clips
                    .iter()
                    .position(|clip| clip.id == id)
                    .ok_or_else(|| format!("unknown effect: {id}"))?;
                self.clips.remove(index);
            }
            EffectCommand::Play {
                id,
                start_ms,
                tracks,
            } => {
                if id.trim().is_empty() || tracks.is_empty() {
                    return Err("an effect needs a non-empty ID and at least one track".into());
                }
                let reserved = self
                    .clips
                    .iter()
                    .filter(|clip| clip.id != id)
                    .map(|clip| clip.cost)
                    .sum::<usize>();
                let remaining = budget.saturating_sub(reserved);
                if tracks.len() > remaining {
                    return Err("effect instance limit exceeded".into());
                }
                let mut clip = Clip {
                    id,
                    start_ms,
                    end_ms: start_ms,
                    tracks: Vec::new(),
                    cost: 0,
                };
                for (index, track) in tracks.into_iter().enumerate() {
                    let end = start_ms
                        .checked_add(u64::from(track.delay_ms) + u64::from(track.duration_ms))
                        .ok_or("effect end time overflow")?;
                    let (bound, cost) = Track::bind(bundle, track)
                        .map_err(|e| format!("effect track {index}: {e}"))?;
                    if cost > remaining - clip.cost {
                        return Err("effect instance limit exceeded".into());
                    }
                    clip.end_ms = clip.end_ms.max(end);
                    clip.cost += cost;
                    clip.tracks.push(bound);
                }
                if let Some(old) = self.clips.iter_mut().find(|c| c.id == clip.id) {
                    *old = clip;
                } else {
                    self.clips.push(clip);
                }
            }
        }
        Ok(())
    }

    pub(super) fn sample(
        &mut self,
        scene_ms: u64,
        actors: &[ActorPose],
        camera: &CameraUniformGpu,
    ) -> &[[f32; STRIDE]] {
        self.advance(scene_ms, actors, Some(camera));
        &self.quads
    }

    pub(super) fn advance(
        &mut self,
        scene_ms: u64,
        actors: &[ActorPose],
        camera: Option<&CameraUniformGpu>,
    ) {
        let time = self.clock_ms.unwrap_or(scene_ms);
        self.quads.clear();
        self.fields.clear();
        self.presets.clear();
        self.clips.retain(|c| time < c.end_ms);
        if !self.clips.is_empty() {
            let poses = actors
                .iter()
                .map(|pose| (pose.actor_id.as_str(), pose))
                .collect();
            let mut canvas = camera.map(|c| Canvas::new(c, &mut self.quads));
            for clip in &mut self.clips {
                for track in &mut clip.tracks {
                    if time < clip.start_ms {
                        track.trail.clear();
                    } else {
                        track.sample(
                            time - clip.start_ms,
                            &poses,
                            canvas.as_mut(),
                            &mut self.fields,
                            &mut self.presets,
                        );
                    }
                }
            }
        }
    }
}
