//! Static metadata belongs to the loaded bundle. World-space queries consume
//! one completed simulation frame and never run the evaluator or drain events.
use super::VoxletEngineRuntime;
use glam::Vec3;
use serde_json::{json, Value};
use std::collections::HashMap;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::skeleton::ClipSample;

#[derive(Default)]
pub(super) struct SurfaceCatalog {
    by_rig: HashMap<String, Vec<Value>>,
    pub instance_points: u64,
}

impl SurfaceCatalog {
    pub fn new(bundle: &VoxletWorldBundle) -> Self {
        let mut out = Self::default();
        let mut instances = HashMap::new();
        for actor in &bundle.actors {
            *instances.entry(actor.rig_id.as_str()).or_insert(0_u64) += 1;
        }
        let assets: HashMap<_, _> = bundle.surfels.iter().map(|s| (s.id.as_str(), s)).collect();
        for binding in &bundle.surfel_bindings {
            let Some(s) = assets.get(binding.surfel_id.as_str()) else {
                continue;
            };
            out.instance_points += s.point_count() as u64
                * instances.get(binding.rig_id.as_str()).copied().unwrap_or(0);
            out.by_rig
                .entry(binding.rig_id.clone())
                .or_default()
                .push(json!({
                    "id": s.id,
                    "pointCount": s.point_count(),
                    "skinned": s.is_skinned(),
                    "rootBoneId": binding.root_bone_id,
                    "jointCount": s.skin.as_ref().map_or(0, |sk| sk.joint_palette.len()),
                    "vramBytes": s.estimated_vram_bytes(),
                    "lodTiers": s.lod_levels.len(),
                    "outlineEnabled": s.outline_enabled,
                }));
        }
        out
    }

    pub fn for_rig(&self, rig: &str) -> &[Value] {
        self.by_rig.get(rig).map_or(&[], Vec::as_slice)
    }
}

/// One bounded comparison per inspector. The load and any discontinuous
/// operation clear this state; repeated reads of one sample are idempotent.
pub(super) struct PoseComparison {
    pub actor_id: String,
    surface_id: String,
    clip_id: String,
    sample_id: u64,
    clock: ClipSample,
    /// Actor-local draw slot, asset index and size determine each sample address.
    layout: Vec<(usize, u32, usize)>,
    points: Vec<Vec3>,
    result: String,
}

impl VoxletEngineRuntime {
    pub fn reset_pose_comparison(&mut self) {
        self.comparison = None;
    }

    /// An empty surface ID selects all surfaces bound to this actor.
    pub fn actor_pose_json(&mut self, actor_id: &str, surface_id: &str) -> String {
        if let (Some(prev), Some(observed)) = (&self.comparison, &self.observed) {
            if prev.actor_id == actor_id
                && prev.surface_id == surface_id
                && prev.sample_id == observed.frame.frame_id
            {
                return prev.result.clone();
            }
        }
        match self.inspect_pose(actor_id, surface_id) {
            Ok(sample) => {
                let result = sample.result.clone();
                self.comparison = Some(sample);
                result
            }
            Err(reason) => {
                self.reset_pose_comparison();
                json!({
                    "ok": false, "reason": reason, "actorId": actor_id,
                    "surfaceId": surface_id, "loadGeneration": self.load_generation,
                })
                .to_string()
            }
        }
    }

    fn inspect_pose(
        &self,
        actor_id: &str,
        surface_id: &str,
    ) -> Result<PoseComparison, &'static str> {
        let bundle = &self.sim.as_ref().ok_or("noScene")?.bundle;
        let actor = bundle
            .actors
            .iter()
            .find(|a| a.id == actor_id)
            .ok_or("unknownActor")?;
        let rig = bundle
            .rigs
            .iter()
            .find(|r| r.id == actor.rig_id)
            .ok_or("invalidBinding")?;
        let observed = self.observed.as_ref().ok_or("noSample")?;
        let pose = observed
            .actors
            .iter()
            .find(|p| p.actor_id == actor_id)
            .ok_or("noSample")?;
        let clock = pose.sampled.ok_or("noActiveClip")?;
        let clip_id = pose.resolved.as_deref().ok_or("noActiveClip")?;
        let sample_id = observed.frame.frame_id;
        let previous = self.comparison.as_ref().filter(|prev| {
            prev.actor_id == actor_id && prev.surface_id == surface_id && prev.clip_id == clip_id
        });
        let inverse = pose.root.inverse();
        if !inverse.is_finite() {
            return Err("invalidBinding");
        }
        let bones: Vec<_> = rig
            .bones
            .iter()
            .zip(&pose.bones)
            .map(|(bone, matrix)| {
                let world = matrix.w_axis.truncate();
                json!({
                    "id": bone.id, "world": world.to_array(),
                    "local": inverse.transform_point3(world).to_array(),
                })
            })
            .collect();
        let sockets: Vec<_> = pose
            .sockets
            .iter()
            .map(|(i, world)| json!({"id": rig.sockets[*i].id, "world": world.to_array()}))
            .collect();
        let ik: Vec<_> = pose
            .ik
            .iter()
            .map(|(i, sol)| {
                json!({
                    "id": rig.bones[*i].id, "root": sol.root_pos.to_array(),
                    "mid": sol.mid_pos.to_array(), "end": sol.end_pos.to_array(),
                })
            })
            .collect();

        let mut layout = Vec::new();
        let mut count = 0_usize;
        for (slot, i) in pose.surfels.clone().enumerate() {
            let draw = &observed.frame.surfel_instances[i];
            let asset = bundle
                .surfels
                .get(draw.surfel_index as usize)
                .ok_or("invalidBinding")?;
            if surface_id.is_empty() || asset.id == surface_id {
                count = count
                    .checked_add(asset.point_count())
                    .ok_or("invalidBinding")?;
                layout.push((slot, draw.surfel_index, asset.point_count()));
            }
        }
        if !surface_id.is_empty() && layout.is_empty() {
            return Err("unknownSurface");
        }

        // Report the exact center bounds of this selection. Use the same
        // bounded sample budget as legacy inspection for the bridge payload.
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let n = count.min(super::particles::MAX_SURFACE_SAMPLES);
        let mut points = Vec::with_capacity(n);
        let mut samples = Vec::with_capacity(n);
        let mut offset = 0;
        for &(slot, asset_index, size) in &layout {
            let draw = pose.surfels.start + slot;
            let asset = &bundle.surfels[asset_index as usize];
            for index in 0..size {
                let world = observed
                    .world_point(bundle, draw, index)
                    .ok_or("invalidBinding")?;
                min = min.min(world);
                max = max.max(world);
                if (offset + index) as u64 == points.len() as u64 * count as u64 / n as u64 {
                    points.push(world);
                    samples.push(json!({
                        "surfaceId": asset.id, "index": index, "world": world.to_array(),
                    }));
                }
            }
            offset += size;
        }
        let comparable =
            previous.filter(|p| !points.is_empty() && p.layout == layout && clock.follows(p.clock));
        let mean = comparable.map(|p| {
            points
                .iter()
                .zip(&p.points)
                .map(|(a, b)| f64::from(a.distance(*b)))
                .sum::<f64>()
                / points.len() as f64
        });
        let result = json!({
            "ok": true, "actorId": actor_id, "surfaceId": surface_id,
            "loadGeneration": self.load_generation, "sampleId": sample_id,
            "sampledTimeMs": clock.sampled_ms, "transformedPointCount": count,
            "bounds": (count > 0).then(|| [min.to_array(), max.to_array()]),
            "bones": bones, "sockets": sockets, "ik": ik, "samples": samples,
            "previousTimeMs": comparable.map(|p| p.clock.sampled_ms),
            "meanDisplacement": mean,
        })
        .to_string();
        Ok(PoseComparison {
            actor_id: actor_id.into(),
            surface_id: surface_id.into(),
            clip_id: clip_id.into(),
            sample_id,
            clock,
            layout,
            points,
            result,
        })
    }
}
