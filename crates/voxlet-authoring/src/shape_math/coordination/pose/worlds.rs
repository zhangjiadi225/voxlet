use super::{binding::Pin, joints, Group, Part, Prepared};
use std::{collections::BTreeMap, mem::size_of_val, sync::Arc};
use voxlet_compiler::entity::{Product, SourceMap};
use voxlet_format::{RigTemplate, VoxletLimits, VoxletWorldBundle};
use voxlet_sim::{
    packet::{HostPacket, JointSpring},
    VoxletSimulation,
};

#[derive(Default)]
pub(in crate::shape_math::coordination) struct Worlds {
    by_rep: BTreeMap<String, World>,
    payload_bytes: usize,
    addresses: usize,
}

struct World {
    sim: VoxletSimulation,
    overrides: Vec<String>,
    joint_overlay: bool,
    // Narrow right endpoints only, shared by all views of this product.
    cuts: BTreeMap<String, Arc<[f32]>>,
}

impl Worlds {
    pub(super) fn charge_addresses(&mut self, count: usize) -> Result<(), String> {
        self.addresses = self.addresses.saturating_add(count);
        if self.addresses > 8_000_000 {
            return Err("coordination exceeds 8000000 source address visits".into());
        }
        Ok(())
    }

    pub(super) fn load(&mut self, rep: &str, bundle: &VoxletWorldBundle) -> Result<(), String> {
        if self.by_rep.contains_key(rep) {
            return Ok(());
        }
        self.payload_bytes = self.payload_bytes.saturating_add(payload_bytes(bundle));
        if self.payload_bytes > VoxletLimits::default().max_uncompressed_bytes {
            return Err("coordination exceeds the combined pose payload budget".into());
        }
        self.by_rep.insert(
            rep.to_owned(),
            World {
                sim: VoxletSimulation::new(bundle.clone()),
                overrides: Vec::new(),
                joint_overlay: false,
                cuts: BTreeMap::new(),
            },
        );
        Ok(())
    }

    pub(super) fn cuts(
        &mut self,
        rep: &str,
        driver: &voxlet_format::RigDriverSpec,
    ) -> Result<Arc<[f32]>, String> {
        let world = self.by_rep.get_mut(rep).ok_or("missing prepared world")?;
        Ok(world
            .cuts
            .entry(driver.id.clone())
            .or_insert_with(|| super::knots::cuts(driver))
            .clone())
    }

    pub(super) fn validate_joints(
        &self,
        rep: &str,
        actor: &str,
        joints: &[joints::Bound],
    ) -> Result<(), String> {
        if joints.is_empty() {
            return Ok(());
        }
        // The real player owns bone resolution, travel, axis and response
        // validation. Preflight once, before even a clip-only observation.
        let world = self.by_rep.get(rep).ok_or("missing prepared world")?;
        world
            .sim
            .validate_packet(&HostPacket::SetActorJointSprings {
                actor_id: actor.to_owned(),
                joints: joints.iter().map(|joint| joint.spec.clone()).collect(),
            })
    }

    pub(super) fn seek(
        &mut self,
        group: &Prepared<'_>,
        time_ms: u32,
        values: Option<&[f32]>,
    ) -> Result<(&VoxletSimulation, Vec<JointSpring>), String> {
        let world = self
            .by_rep
            .get_mut(&group.rep)
            .ok_or("missing prepared world")?;
        let sim = &mut world.sim;
        let had_joints = world.joint_overlay;
        if had_joints {
            sim.try_apply_packet(HostPacket::SetActorJointSprings {
                actor_id: group.actor.clone(),
                joints: Vec::new(),
            })?;
            world.joint_overlay = false;
        }
        // Seeking changes the clip, but deliberately preserves host input.
        // Release even the previous view's extra inputs before any new seek.
        for name in world.overrides.drain(..) {
            sim.try_apply_packet(HostPacket::ClearAgentParam {
                actor_id: group.actor.clone(),
                name,
            })?;
        }
        // Joint releases use scene time, not the looped clip sample. A
        // timeline seek without a group leaves every actor clock independent.
        let scene_ms = group.scene_ms(time_ms);
        if !group.joints.is_empty() || sim.time_ms != scene_ms {
            sim.try_apply_packet(HostPacket::SeekTimeline {
                time_ms: scene_ms,
                group: None,
            })?;
        }
        sim.seek_actor_time_ms(&group.actor, &group.action, u64::from(time_ms))?;
        let mut requested = Vec::new();
        if let Some(values) = values {
            for input in &group.inputs {
                // This path validates kind, host permission and compiled range.
                sim.try_apply_packet(HostPacket::SetAgentParam {
                    actor_id: group.actor.clone(),
                    name: input.name.clone(),
                    value: values[input.axis],
                })?;
                world.overrides.push(input.name.clone());
            }
            if !group.joints.is_empty() {
                requested = group.joints.iter().map(|j| j.applied(values)).collect();
                sim.try_apply_packet(HostPacket::SetActorJointSprings {
                    actor_id: group.actor.clone(),
                    joints: requested.clone(),
                })?;
                world.joint_overlay = true;
            }
        }
        let actual = if had_joints || !group.joints.is_empty() {
            sim.actor_joint_springs(&group.actor)
                .ok_or("missing isolated actor")?
        } else {
            Vec::new()
        };
        if actual != requested {
            return Err("joint spring readback differs from the requested controls".into());
        }
        Ok((sim, actual))
    }
}

impl Prepared<'_> {
    pub(super) fn scene_ms(&self, time_ms: u32) -> u64 {
        // Preserve the original isolated zero scene clock for ordinary groups.
        if self.joints.is_empty() {
            0
        } else {
            u64::from(time_ms)
        }
    }
}

// Estimate major resident streams, not allocator overhead. Count each
// vector by its length; string lengths come from metadata, never pixel data.
#[derive(Default)]
struct Payload(usize);

impl Payload {
    fn add(&mut self, size: usize) {
        self.0 = self.0.saturating_add(size);
    }

    fn stream<T>(&mut self, data: &[T]) {
        self.add(size_of_val(data));
    }

    fn names(&mut self, names: &[String]) {
        self.stream(names);
        for name in names {
            self.add(name.len());
        }
    }

    fn named<T>(&mut self, map: &BTreeMap<String, T>) {
        self.add(map.len().saturating_mul(std::mem::size_of::<(String, T)>()));
        for name in map.keys() {
            self.add(name.len());
        }
    }
}

/// Charge each distinct loaded product before caching it for multiple views.
/// Packed point data and source identities stay shared across simulations.
pub(in crate::shape_math::coordination) fn charge_product(
    remaining: &mut usize,
    product: &Product,
) -> Result<(), String> {
    let mut bytes = Payload::default();
    match &product.locations {
        SourceMap::Pixels { .. } => {
            return Err(
                "baked pixels have no runtime part drivers; use live layers or a surface".into(),
            );
        }
        SourceMap::Surface { parts } => {
            bytes.named(parts);
            for part in parts.values() {
                bytes.add(part.surfel_id.as_ref().map_or(0, String::len));
                bytes.names(&part.patches);
                bytes.stream(&part.points);
                bytes.named(&part.anchors);
                bytes.named(&part.point_ids);
                // Erased point names also remain resident in the source map.
                for names in part.point_ids.values() {
                    bytes.names(names);
                }
            }
        }
        SourceMap::LiveLayers { tiles, .. } => {
            bytes.named(tiles);
            for tile in tiles.values() {
                bytes.add(tile.card_id.len());
            }
        }
    }
    for surface in &product.bundle.surfels {
        bytes.stream(surface.points.as_slice());
    }
    bytes.add(payload_bytes(&product.bundle));
    *remaining = remaining
        .checked_sub(bytes.0)
        .ok_or("coordination exceeds the combined source product budget")?;
    Ok(())
}

// Only these streams are cloned into each representation's simulation.
fn payload_bytes(bundle: &VoxletWorldBundle) -> usize {
    let mut bytes = Payload::default();
    bytes.stream(&bundle.cards);
    for card in &bundle.cards {
        bytes.add(card.id.len());
        for stream in [&card.rgba_frames, &card.indexed_delta_frames, &card.frames] {
            bytes.stream(stream);
            for frame in stream {
                bytes.add(frame.len());
            }
        }
        bytes.stream(&card.card_palette);
    }
    bytes.stream(&bundle.surfels);
    for surface in &bundle.surfels {
        bytes.add(surface.id.len());
        if let Some(skin) = &surface.skin {
            bytes.stream(&skin.influences);
            bytes.stream(&skin.extended_joints);
            bytes.stream(&skin.joint_palette);
            bytes.stream(&skin.bone_weighted_centroids);
            bytes.stream(&skin.bone_local_bounds);
        }
        if let Some(table) = &surface.morph_table {
            bytes.stream(&table.targets);
            for target in &table.targets {
                bytes.add(target.name.len());
                bytes.stream(&target.deltas);
            }
        }
    }
    for binding in &bundle.surfel_bindings {
        bytes.stream(&binding.inverse_bind_matrices);
    }
    for rig in &bundle.rigs {
        bytes.stream(&rig.bones);
        bytes.stream(&rig.clips);
        for clip in &rig.clips {
            bytes.stream(&clip.tracks);
            for track in &clip.tracks {
                bytes.add(track.bone_id.len());
                bytes.stream(&track.keyframes);
            }
        }
        if let Some(ext) = &rig.extensions {
            if let Some(live) = &ext.live_layers {
                bytes.stream(&live.layers);
                for layer in &live.layers {
                    bytes.stream(&layer.frames);
                    bytes.named(&layer.anchors);
                    for tile in &layer.frames {
                        bytes.add(tile.card_id.len());
                    }
                }
            }
            bytes.stream(&ext.params);
            bytes.stream(&ext.drivers);
            for driver in &ext.drivers {
                bytes.stream(&driver.samples);
            }
            bytes.named(&ext.clip_extensions);
            for clip in ext.clip_extensions.values() {
                bytes.stream(&clip.param_tracks);
                bytes.stream(&clip.morph_tracks);
                bytes.stream(&clip.appearance_tracks);
                for track in clip.param_tracks.iter().chain(&clip.morph_tracks) {
                    bytes.stream(&track.keyframes);
                }
                for track in &clip.appearance_tracks {
                    bytes.stream(&track.visibility_keys);
                    bytes.stream(&track.material_keys);
                }
            }
        }
    }
    bytes.0
}

// Relative work units, not timings. Include the player's complete pose and
// draw preparation, even for requests that read just one joint on a huge rig.
pub(super) fn frame_work(
    rig: &RigTemplate,
    bundle: &VoxletWorldBundle,
    group: &Group,
    parts: &[Part<'_>],
    inputs: usize,
) -> u64 {
    let bones = rig.bones.len() as u64;
    let drivers = rig.extensions.as_ref();
    let params = drivers.map_or(0, |e| e.params.len()) as u64;
    let mut base = 1 + bones * 4 + params + rig.clips.len() as u64;
    let mut morphs = 0;
    let mut read = 0;
    if !group.joints.is_empty() {
        let count = group.joints.len() as u64;
        // Each packet binds the whole skeleton, sorts the requested bones and
        // evaluates a fixed number of oscillator samples per active bone.
        read += bones + count * (16 + u64::from(count.ilog2()));
    }
    for surface in &bundle.surfels {
        base += surface.skin.as_ref().map_or(1, |s| s.joint_palette.len()) as u64;
        if let Some(table) = &surface.morph_table {
            morphs += table.targets.len() as u64;
            for part in parts
                .iter()
                .filter(|p| p.surface.and_then(|s| s.surfel_id.as_ref()) == Some(&surface.id))
            {
                // Joint markers and erased samples never call local_and_matrix.
                // Charge every target for every actual particle, including
                // targets that may only affect radius or normals.
                let particles = part
                    .pins
                    .iter()
                    .filter(|(_, pin)| matches!(pin, Pin::Particle(_)))
                    .count() as u64;
                read += part.position_targets.len() as u64;
                for target in &table.targets {
                    read += particles * (2 + u64::from(target.deltas.len().max(1).ilog2()));
                }
            }
        }
    }
    base += morphs;
    if let Some(ext) = drivers {
        base += 8 * ext.drivers.len() as u64;
        base += ext
            .clip_extensions
            .values()
            .map(|tracks| {
                tracks.param_tracks.len() as u64 * params
                    + tracks
                        .appearance_tracks
                        .iter()
                        .map(|track| {
                            bones
                                + track.visibility_keys.len() as u64
                                + track.material_keys.len() as u64
                        })
                        .sum::<u64>()
                    + tracks.morph_tracks.len() as u64 * (morphs + bundle.surfels.len() as u64)
            })
            .max()
            .unwrap_or_default();
    }
    let passes = if group.camera.is_some() { 2 } else { 1 };
    passes * base
        + read
        + (2 * inputs as u64 * params)
        + parts.len() as u64 * (bones + 2 * bundle.surfels.len() as u64)
        + 4 * group.markers.len() as u64
}
