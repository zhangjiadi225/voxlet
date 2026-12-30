//! Static metadata belongs to the loaded bundle. World-space queries consume
//! one completed simulation frame and never run the evaluator or drain events.
use super::VoxletEngineRuntime;
use glam::Vec3;
use serde_json::{json, Value};
use std::collections::HashMap;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::observation::{ActorPose, ObservedFrame};
use voxlet_sim::skeleton::ClipSample;
use voxlet_sim::{CameraState, ViewSpec};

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

/// Bounded pose comparison cache key isolating actors, surfaces, views, cameras, and parameters (M4).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct PoseCacheKey {
    pub load_generation: u64,
    pub actor_id: String,
    pub surface_id: String,
    pub view_id: String,
    pub camera_version: u64,
    pub param_version: u64,
    camera: Option<[u32; 8]>,
}

const MAX_POSE_CACHE_ENTRIES: usize = 32;

/// One bounded comparison per cache key. The load and any discontinuous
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
        self.comparison.clear();
    }

    pub fn runtime_capabilities_json(&self) -> String {
        Self::capabilities_json()
    }

    pub(super) fn capabilities_json() -> String {
        let authoring = cfg!(any(
            all(target_arch = "wasm32", feature = "web-compiler"),
            all(not(target_arch = "wasm32"), feature = "native-compiler"),
        ));
        json!({
            "runtimeActors": true,
            "actorControl": true,
            "actorPoseLayers": true,
            "actorJointSprings": true,
            "sessionEdits": true,
            "layerMasks": true,
            "layerBend": true,
            "liveLayerPicking": true,
            "liveLayerHitRegions": true,
            "animationEvents": true,
            "effectTimeline": true,
            "rigDrivers": true,
            "sparseMorph": true,
            "discreteAppearance": true,
            "poseReadback": true,
            "viewPoseReadback": true,
            "captureTake": true,
            "replayTake": true,
            "rigDriverExport": authoring,
            "sparseMorphExport": authoring,
        })
        .to_string()
    }

    /// Attachment points and controls from the last completed world pose.
    /// Unlike geometry inspection this never visits a particle or changes
    /// the displacement baseline. An invalidated sample stays unavailable.
    pub fn actor_joints_json(&self, actor_id: &str) -> Option<String> {
        let observed = self.actor_sample(actor_id)?;
        let pose = observed.actors.iter().find(|a| a.actor_id == actor_id)?;
        let rig = self
            .sim
            .as_ref()?
            .bundle
            .rigs
            .iter()
            .find(|r| r.id == pose.rig_id)?;
        if rig.bones.len() != pose.bones.len() {
            return None;
        }
        let bones: Vec<_> = rig
            .bones
            .iter()
            .zip(&pose.bones)
            .map(|(bone, m)| json!({"id": bone.id, "world": m.w_axis.truncate().to_array()}))
            .collect();
        Some(
            json!({
                "actorId": actor_id, "loadGeneration": self.load_generation,
                "sampleId": observed.frame.frame_id, "bones": bones,
                "resolvedParams": pose.resolved_params,
            })
            .to_string(),
        )
    }

    /// An empty surface ID selects all surfaces bound to this actor (world scope, no camera offsets).
    pub fn actor_pose_json(&mut self, actor_id: &str, surface_id: &str) -> String {
        let param_version = self
            .sim
            .as_ref()
            .map_or(0, |s| s.actor_param_version(actor_id));
        let key = PoseCacheKey {
            load_generation: self.load_generation,
            actor_id: actor_id.to_owned(),
            surface_id: surface_id.to_owned(),
            view_id: String::new(),
            camera_version: 0,
            camera: None,
            param_version,
        };
        let sample = self.actor_sample(actor_id);
        if let (Some(prev), Some(observed)) = (self.comparison.get(&key), sample) {
            if prev.sample_id == observed.frame.frame_id {
                return prev.result.clone();
            }
        }
        let res = (|| {
            let sim = self.sim.as_ref().ok_or("noScene")?;
            if !sim.bundle.actors.iter().any(|a| a.id == actor_id) {
                return Err("unknownActor");
            }
            let observed = sample.ok_or("noSample")?;
            let pose = observed
                .actors
                .iter()
                .find(|p| p.actor_id == actor_id)
                .ok_or("noSample")?;
            let previous = self.comparison.get(&key);
            let sample = self.inspect_pose_from(
                &sim.bundle,
                observed,
                pose,
                actor_id,
                surface_id,
                "world",
                None,
                0,
                param_version,
                sim.actor_param_diagnostics(actor_id),
                None,
                previous,
            )?;
            Ok::<_, &'static str>(sample)
        })();
        match res {
            Ok(sample) => {
                let result = sample.result.clone();
                if self.comparison.len() >= MAX_POSE_CACHE_ENTRIES {
                    self.comparison.clear();
                }
                self.comparison.insert(key, sample);
                result
            }
            Err(reason) => {
                self.comparison.remove(&key);
                json!({
                    "ok": false, "reason": reason, "actorId": actor_id,
                    "surfaceId": surface_id, "scope": "world",
                    "loadGeneration": self.load_generation,
                })
                .to_string()
            }
        }
    }

    /// Read-only view-relative pose query. Evaluates `view_json` against the current
    /// `ObservedFrame` without advancing simulation clocks, draining events, or polluting
    /// the world comparison cache (M4).
    pub fn actor_pose_for_view_json(
        &mut self,
        actor_id: &str,
        surface_id: &str,
        view_json: &str,
    ) -> String {
        let invalid = || {
            json!({"ok":false, "reason":"invalidResponse", "actorId":actor_id, "surfaceId":surface_id,
                "scope":"view", "loadGeneration":self.load_generation}).to_string()
        };
        let Ok(parsed) = serde_json::from_str::<Value>(view_json) else {
            return invalid();
        };
        let (Some(id), Some(camera_version), Ok(target), Some(yaw), Some(pitch), Some(height)) = (
            parsed["view_id"].as_str(),
            parsed["camera_version"].as_u64(),
            serde_json::from_value::<[f32; 3]>(parsed["target"].clone()),
            parsed["yaw_rad"].as_f64(),
            parsed["pitch_rad"].as_f64(),
            parsed["ortho_height_voxels"].as_f64(),
        ) else {
            return invalid();
        };
        let view_id = id.to_owned();
        let target = Vec3::from_array(target);
        let (yaw_rad, pitch_rad, ortho_height_voxels) = (yaw as f32, pitch as f32, height as f32);
        let optional = |key: &str, default: f32| {
            parsed
                .get(key)
                .map_or(default, |v| v.as_f64().unwrap_or(f64::NAN) as f32)
        };
        let parallax_strength = optional("parallax_strength", 0.0);
        let lod_bias = optional("lod_bias", 1.0);
        let camera = [
            target.x,
            target.y,
            target.z,
            yaw_rad,
            pitch_rad,
            ortho_height_voxels,
            parallax_strength,
            lod_bias,
        ];
        if view_id.trim().is_empty()
            || !camera.iter().all(|x| x.is_finite())
            || ortho_height_voxels <= 0.0
            || lod_bias <= 0.0
        {
            return invalid();
        }
        let spec = ViewSpec {
            view_id: view_id.clone(),
            camera: CameraState {
                target,
                yaw_rad,
                pitch_rad,
                ortho_height_voxels,
            },
            camera_version,
            parallax_strength,
            lod_bias,
        };
        let param_version = self
            .sim
            .as_ref()
            .map_or(0, |s| s.actor_param_version(actor_id));
        let key = PoseCacheKey {
            load_generation: self.load_generation,
            actor_id: actor_id.to_owned(),
            surface_id: surface_id.to_owned(),
            view_id: view_id.clone(),
            camera: Some(camera.map(f32::to_bits)),
            camera_version,
            param_version,
        };
        let sample = self.actor_sample(actor_id);
        if let (Some(prev), Some(observed)) = (self.comparison.get(&key), sample) {
            if prev.sample_id == observed.frame.frame_id {
                return prev.result.clone();
            }
        }
        let res = (|| {
            let sim = self.sim.as_ref().ok_or("noScene")?;
            if !sim.bundle.actors.iter().any(|a| a.id == actor_id) {
                return Err("unknownActor");
            }
            let observed = sample.ok_or("noSample")?;
            let view_frame = sim.evaluate_view(observed, &spec);
            let wrapped = ObservedFrame {
                frame: view_frame.frame,
                actors: view_frame.actors,
            };
            let pose = wrapped
                .actors
                .iter()
                .find(|p| p.actor_id == actor_id)
                .ok_or("noSample")?;
            let view_diags = view_frame.diagnostics.get(actor_id).map(Vec::as_slice);
            let previous = self.comparison.get(&key);
            let sample = self.inspect_pose_from(
                &sim.bundle,
                &wrapped,
                pose,
                actor_id,
                surface_id,
                "view",
                Some(&view_id),
                camera_version,
                param_version,
                sim.actor_param_diagnostics(actor_id),
                view_diags,
                previous,
            )?;
            Ok::<_, &'static str>(sample)
        })();
        match res {
            Ok(sample) => {
                let result = sample.result.clone();
                if self.comparison.len() >= MAX_POSE_CACHE_ENTRIES {
                    self.comparison.clear();
                }
                self.comparison.insert(key, sample);
                result
            }
            Err(reason) => {
                self.comparison.remove(&key);
                json!({
                    "ok": false, "reason": reason, "actorId": actor_id,
                    "surfaceId": surface_id, "scope": "view",
                    "viewId": view_id, "cameraVersion": camera_version,
                    "loadGeneration": self.load_generation,
                })
                .to_string()
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn inspect_pose_from(
        &self,
        bundle: &VoxletWorldBundle,
        observed: &ObservedFrame,
        pose: &ActorPose,
        actor_id: &str,
        surface_id: &str,
        scope: &str,
        view_id: Option<&str>,
        camera_version: u64,
        param_version: u64,
        param_diagnostics: &[voxlet_sim::ParamDiagnostic],
        view_diagnostics: Option<&[voxlet_sim::ViewDriverDiag]>,
        previous: Option<&PoseComparison>,
    ) -> Result<PoseComparison, &'static str> {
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
        let clock = pose.sampled.ok_or("noActiveClip")?;
        let clip_id = pose.resolved.as_deref().ok_or("noActiveClip")?;
        let sample_id = observed.frame.frame_id;
        let previous = previous.filter(|prev| {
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
        let hidden_bones: Vec<&str> = pose
            .hidden_bones
            .iter()
            .filter_map(|&bi| rig.bones.get(bi).map(|b| b.id.as_str()))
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
        let mut morph_weights = Vec::new();
        let mut count = 0_usize;
        for (slot, i) in pose.surfels.clone().enumerate() {
            let draw = &observed.frame.surfel_instances[i];
            let asset = bundle
                .surfels
                .get(draw.surfel_index as usize)
                .ok_or("invalidBinding")?;
            if surface_id.is_empty() || asset.id == surface_id {
                if let Some(table) = &asset.morph_table {
                    let offset = draw.morph_weight_offset as usize;
                    let weights = observed
                        .frame
                        .surfel_morph_weights
                        .get(offset..offset + draw.morph_weight_count as usize)
                        .filter(|weights| weights.len() == table.targets.len())
                        .ok_or("invalidBinding")?;
                    for (target, weight) in table.targets.iter().zip(weights) {
                        morph_weights.push(
                            json!({"surfaceId": asset.id, "target": target.name, "weight": weight}),
                        );
                    }
                }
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
            "requestedTimeMs": pose.clock_ms, "frameTimeMs": observed.frame.time_ms,
            "requestedClipId": pose.requested, "resolvedClipId": clip_id,
            "camera": voxlet_sim::observation::ReplayCamera::from(observed.frame.camera),
            "morphWeights": morph_weights,
            "transition": pose.transition.as_ref().map(|t| json!({
                "fromClipId":t.from_clip_id, "toClipId":t.to_clip_id, "weight":t.weight
            })),
            "scope": scope, "viewId": view_id, "cameraVersion": camera_version,
            "paramVersion": param_version,
            "resolvedParams": pose.resolved_params,
            "paramDiagnostics": param_diagnostics,
            "viewDiagnostics": view_diagnostics.unwrap_or(&[]),
            "variantClip": pose.variant_clip,
            "variantBasis": pose.variant_basis,
            "hiddenBones": hidden_bones,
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
