//! Pure read-only per-view evaluation (M3).
//!
//! Derives camera-relative helper corrections, morph weights, and appearance overrides
//! from an already-stepped `ObservedFrame` without mutating simulation clocks, events,
//! or particle queues.

use std::collections::{BTreeMap, HashMap};

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use voxlet_format::{
    RigDriverInput, RigDriverSampleValue, RigDriverScope, RigDriverSpec, RigTemplate,
};

use crate::camera::CameraState;
use crate::observation::{ActorPose, ObservedFrame};
use crate::skeleton::{
    evaluate_compiled_actor_skeleton, finish_cards, sample_driver_value, CardDeformContext,
    ClipCrossFade,
};
use crate::{SimFrameSnapshot, VoxletSimulation};

#[derive(Debug, Clone)]
pub struct ViewSpec {
    pub view_id: String,
    pub camera: CameraState,
    pub camera_version: u64,
    pub parallax_strength: f32,
    pub lod_bias: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewCoverage {
    Covered,
    Uncovered { reason: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewDriverDiag {
    pub driver_id: String,
    pub reference_bone: String,
    pub azimuth_deg: Option<f32>,
    pub neighbors: Option<[f32; 2]>,
    pub blend_weight: Option<f32>,
    pub coverage: ViewCoverage,
}

#[derive(Debug)]
pub struct EvaluatedViewFrame {
    pub view_id: String,
    pub frame_id: u64,
    pub camera_version: u64,
    pub frame: SimFrameSnapshot,
    pub actors: Vec<ActorPose>,
    pub diagnostics: BTreeMap<String, Vec<ViewDriverDiag>>,
}

/// Normalize angle in degrees into the half-open interval `[-180.0, 180.0)`.
pub fn wrap_deg_half_open(deg: f32) -> f32 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

/// Scale a driver sample delta toward identity by fade factor `fade` in `[0, 1]`.
fn fade_sample_value(value: RigDriverSampleValue, fade: f32) -> RigDriverSampleValue {
    let f = fade.clamp(0.0, 1.0);
    match value {
        RigDriverSampleValue::Scalar { value } => RigDriverSampleValue::Scalar { value: value * f },
        RigDriverSampleValue::Trs {
            translation,
            rotation_quat,
            scale,
        } => RigDriverSampleValue::Trs {
            translation: [translation[0] * f, translation[1] * f, translation[2] * f],
            rotation_quat: Quat::IDENTITY
                .slerp(Quat::from_array(rotation_quat).normalize(), f)
                .normalize()
                .to_array(),
            scale: [
                1.0 + (scale[0] - 1.0) * f,
                1.0 + (scale[1] - 1.0) * f,
                1.0 + (scale[2] - 1.0) * f,
            ],
        },
        other => other,
    }
}

/// Immutable inputs required to replay directional assets and helper bones. Camera-independent
/// actors keep their original draw ranges and never allocate these copies.
#[derive(Debug, Clone)]
pub(crate) struct ActorViewInput {
    pub layer_edits: Option<crate::layers::Edits>,
    pub motion_seed: usize,
    pub preview_driver: Option<std::sync::Arc<RigDriverSpec>>,
    pub world_pos: Vec3,
    pub effective_yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub actor_scale: f32,
    pub actor_scale_mul: Vec3,
    pub deform: CardDeformContext,
    pub subframe_smooth: bool,
    pub rotations: HashMap<String, (f32, Quat)>,
    pub reference_rotations: Vec<Quat>,
    pub overrides: HashMap<String, f32>,
    pub interaction_params: Option<HashMap<String, f32>>,
    pub socket_parts: Vec<Option<usize>>,
    pub palette_remap: Vec<(u8, u8)>,
    pub surfel_outline_override: Option<bool>,
    pub previous: Option<PreviousClip>,
}

#[derive(Debug, Clone)]
pub(crate) struct PreviousClip {
    pub clip_id: String,
    pub clock_ms: f64,
    pub weight: f32,
    pub frames: HashMap<String, u32>,
    pub arc_strength: f32,
}

fn sample_view_driver(
    drv: &RigDriverSpec,
    rig: &RigTemplate,
    inputs: &ActorViewInput,
    to_camera: Vec3,
    parallax: f32,
) -> Option<(ViewDriverDiag, Option<RigDriverSampleValue>)> {
    let RigDriverInput::ViewAzimuthDeg {
        reference_bone_index,
        front_axis,
        right_axis,
        zero_offset_deg,
        transition_deg,
    } = drv.input
    else {
        return None;
    };
    let index = reference_bone_index as usize;
    let mut diag = ViewDriverDiag {
        driver_id: drv.id.clone(),
        reference_bone: rig
            .bones
            .get(index)
            .map(|b| b.id.clone())
            .unwrap_or_default(),
        azimuth_deg: None,
        neighbors: None,
        blend_weight: None,
        coverage: ViewCoverage::Covered,
    };
    let uncovered = |mut diag: ViewDriverDiag, reason: &str| {
        diag.coverage = ViewCoverage::Uncovered {
            reason: reason.to_owned(),
        };
        Some((diag, None))
    };
    if parallax.abs() > 0.005 {
        return uncovered(diag, "parallax_camera");
    }
    // Keep the quaternion produced by the hierarchy. Extracting it from a scaled world
    // matrix introduces errors when a rotated child inherits non-uniform parent scale.
    let Some(reference) = inputs.reference_rotations.get(index) else {
        return uncovered(diag, "missing_reference_bone");
    };
    let local = reference.conjugate() * to_camera;
    let front = local.dot(Vec3::from_array(front_axis).normalize_or_zero());
    let right = local.dot(Vec3::from_array(right_axis).normalize_or_zero());
    if !local.is_finite() || right.hypot(front) < 1e-4 {
        return uncovered(diag, "degenerate_horizontal_projection");
    }
    let az = wrap_deg_half_open(right.atan2(front).to_degrees() - zero_offset_deg);
    diag.azimuth_deg = Some(az);
    let (first, last) = (drv.samples.first()?, drv.samples.last()?);
    let (value, neighbors, blend) = if az >= first.input && az <= last.input {
        sample_driver_value(&drv.samples, az)?
    } else {
        // Outside a calibrated interval fade only the endpoint on this side of the seam.
        let edge = if az < first.input { first } else { last };
        let distance = (az - edge.input).abs();
        let neighbors = [edge.input, edge.input];
        if transition_deg <= 0. || distance >= transition_deg {
            diag.neighbors = Some(neighbors);
            diag.blend_weight = Some(0.);
            return uncovered(diag, "outside_calibrated_range");
        }
        let fade = 1. - distance / transition_deg;
        (fade_sample_value(edge.value.clone(), fade), neighbors, fade)
    };
    diag.neighbors = Some(neighbors);
    diag.blend_weight = Some(blend);
    Some((diag, Some(value)))
}

impl VoxletSimulation {
    pub(crate) fn has_view_drivers(&self) -> bool {
        self.bundle.rigs.iter().any(|rig| {
            rig.extensions.as_ref().is_some_and(|ext| {
                ext.drivers
                    .iter()
                    .any(|d| d.scope == RigDriverScope::ViewRelative)
            })
        })
    }

    /// Render the main camera while retaining the uncorrected world for observations.
    pub fn main_view_frame<'a>(
        &self,
        base: &'a ObservedFrame,
    ) -> std::borrow::Cow<'a, SimFrameSnapshot> {
        match self.evaluated_main_view(base) {
            Some(view) => std::borrow::Cow::Owned(view.frame),
            None => std::borrow::Cow::Borrowed(&base.frame),
        }
    }

    /// Only allocate a view copy when the camera changes the resolved poses.
    pub fn evaluated_main_view(&self, base: &ObservedFrame) -> Option<EvaluatedViewFrame> {
        if !self.has_view_drivers() {
            return None;
        }
        let v = ViewSpec {
            view_id: String::new(),
            camera: base.frame.camera,
            camera_version: base.frame.camera_version,
            parallax_strength: base.frame.parallax_strength,
            lod_bias: base.frame.surfel_lod_bias,
        };
        Some(self.evaluate_view(base, &v))
    }

    /// View copies retain bursts. The renderer consumes them once per frame ID regardless
    /// of which view renders first. This function never advances clocks or drains events.
    pub fn evaluate_view(&self, base: &ObservedFrame, view: &ViewSpec) -> EvaluatedViewFrame {
        let mut frame = base.frame.clone();
        frame.camera = view.camera;
        frame.view_id.clone_from(&view.view_id);
        frame.camera_version = view.camera_version;
        frame.parallax_strength = view.parallax_strength;
        frame.surfel_lod_bias = view.lod_bias;
        let mut actors = Vec::with_capacity(base.actors.len());
        let mut diagnostics = BTreeMap::new();
        let (_, _, _, forward, _, _) = view.camera.ortho_basis(1.0);
        if let Some(first) = base.actors.first() {
            // Placed cards have no actor. Retain that prefix.
            frame.card_instances.truncate(first.cards.start);
            frame.brick_instances.clear();
            frame.layer_instances.clear();
            frame.surfel_instances.clear();
            frame.surfel_skin_matrices.clear();
            frame.surfel_morph_weights.clear();
        }
        for pose in &base.actors {
            let Some(inputs) = &pose.view_input else {
                actors.push(copy_draws(pose, &base.frame, &mut frame));
                continue;
            };
            let Some(&ri) = self.rig_lookup.get(&pose.rig_id) else {
                continue;
            };
            let Some(spec) = self
                .bundle
                .actors
                .get(pose.actor_index)
                .filter(|a| a.id == pose.actor_id)
            else {
                continue;
            };
            let rig = &self.bundle.rigs[ri];
            let mut values = HashMap::new();
            if let Some(ext) = &rig.extensions {
                for drv in ext
                    .drivers
                    .iter()
                    .filter(|d| d.scope == RigDriverScope::ViewRelative)
                {
                    let drv = inputs
                        .preview_driver
                        .as_deref()
                        .filter(|edit| edit.id == drv.id)
                        .unwrap_or(drv);
                    if let Some((diag, value)) =
                        sample_view_driver(drv, rig, inputs, -forward, view.parallax_strength)
                    {
                        diagnostics
                            .entry(pose.actor_id.clone())
                            .or_insert_with(Vec::new)
                            .push(diag);
                        if let Some(value) = value {
                            values.insert(drv.id.clone(), value);
                        }
                    }
                }
            }
            let rotations = inputs
                .rotations
                .iter()
                .map(|(name, &value)| ((pose.actor_index, name.as_str()), value))
                .collect();
            let previous = inputs.previous.as_ref().map(|p| ClipCrossFade {
                prev_clip_id: &p.clip_id,
                prev_clock_ms: p.clock_ms,
                weight: p.weight,
                prev_frames: &p.frames,
                arc_strength: p.arc_strength,
            });
            let cards_before = frame.card_instances.len();
            // Reuse the draw evaluator for every kind of visual, including 4/8-way cards,
            // skinned surface bounds, discrete visibility and helper descendants.
            evaluate_compiled_actor_skeleton(
                pose.actor_index,
                inputs.motion_seed,
                spec,
                rig,
                &self.compiled_rigs[ri],
                &self.actors[pose.actor_index].visual_overrides,
                inputs.world_pos,
                inputs.effective_yaw,
                inputs.pitch,
                inputs.roll,
                inputs.actor_scale,
                inputs.actor_scale_mul,
                &pose.requested,
                pose.clock_ms,
                pose.pose_layers.as_ref(),
                pose.joint_springs.as_ref(),
                base.frame.time_ms,
                view.camera.yaw_rad,
                inputs.deform,
                &inputs.overrides,
                inputs.interaction_params.as_ref(),
                None,
                &self.bundle.bricks,
                &self.bundle.cards,
                &self.bundle.surfels,
                &self.bundle.surfel_bindings,
                &self.brick_lookup,
                &self.card_lookup,
                &self.surfel_lookup,
                &self.weight_ramps,
                inputs.surfel_outline_override,
                &rotations,
                previous,
                &inputs.socket_parts,
                &inputs.palette_remap,
                &mut frame.brick_instances,
                &mut frame.card_instances,
                &mut frame.surfel_instances,
                &mut frame.surfel_skin_matrices,
                &mut frame.surfel_morph_weights,
                inputs.subframe_smooth,
                None,
                Some(&values),
                inputs.layer_edits.as_ref(),
                &mut frame.layer_instances,
                Some(&mut actors),
            );
            if let Some(projection) = self
                .bundle
                .environment
                .staging
                .as_ref()
                .and_then(|stage| stage.projection(&spec.id))
            {
                for card in &mut frame.card_instances[cards_before..] {
                    card.backdrop = Some(projection);
                }
            }
            if inputs.previous.is_none() {
                finish_cards(
                    &mut frame.card_instances[cards_before..],
                    inputs.subframe_smooth,
                );
            }
            // Keep the logical anchor and contact probes. socket_transforms
            // stays view-specific to match the actual on-screen attachment.
            if let Some(derived) = actors.last_mut() {
                derived.placement = pose.placement;
                derived.frame_remainder_ms = pose.frame_remainder_ms;
                derived.sockets.clone_from(&pose.sockets);
                derived.ik.clone_from(&pose.ik);
            }
        }
        frame.actor_particles.retain_mut(|cue| cue.rebind(&actors));
        EvaluatedViewFrame {
            view_id: view.view_id.clone(),
            frame_id: base.frame.frame_id,
            camera_version: view.camera_version,
            frame,
            actors,
            diagnostics,
        }
    }
}

/// Earlier actors may become hidden in this view. Compact the later draw ranges
/// and remap palette and weight offsets together.
fn copy_draws(src: &ActorPose, base: &SimFrameSnapshot, frame: &mut SimFrameSnapshot) -> ActorPose {
    let mut pose = src.clone();
    let start = frame.layer_instances.len();
    frame
        .layer_instances
        .extend_from_slice(&base.layer_instances[src.layers.clone()]);
    pose.layers = start..frame.layer_instances.len();
    let start = frame.brick_instances.len();
    frame
        .brick_instances
        .extend_from_slice(&base.brick_instances[src.bricks.clone()]);
    pose.bricks = start..frame.brick_instances.len();
    let start = frame.card_instances.len();
    frame
        .card_instances
        .extend_from_slice(&base.card_instances[src.cards.clone()]);
    pose.cards = start..frame.card_instances.len();
    let start = frame.surfel_instances.len();
    for mut draw in base.surfel_instances[src.surfels.clone()].iter().copied() {
        let m = draw.matrix_offset as usize;
        let w = draw.morph_weight_offset as usize;
        draw.matrix_offset = frame.surfel_skin_matrices.len() as u32;
        draw.morph_weight_offset = frame.surfel_morph_weights.len() as u32;
        frame
            .surfel_skin_matrices
            .extend_from_slice(&base.surfel_skin_matrices[m..m + draw.matrix_count as usize]);
        frame
            .surfel_morph_weights
            .extend_from_slice(&base.surfel_morph_weights[w..w + draw.morph_weight_count as usize]);
        frame.surfel_instances.push(draw);
    }
    pose.surfels = start..frame.surfel_instances.len();
    pose
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::HostPacket;
    use voxlet_format::{
        ActorBehavior, BoneVisual, BundleMetadata, CameraPreset, EnvironmentSpec, LoopMode,
        MaterialPalette, MotionClip3D, RigBoneSpec, RigDriverCombine, RigDriverSample,
        RigDriverSpec, RigDriverTarget, RigExtensions, RigTemplate, SceneActorSpec, SurfaceMode,
        VoxletWorldBundle,
    };

    fn test_sim_with_view_driver(parent_rot: Quat) -> VoxletSimulation {
        let rig = RigTemplate {
            id: "r0".into(),
            walk_reference_speed: 1.0,
            bones: vec![
                RigBoneSpec {
                    id: "ref_bone".into(),
                    parent_index: None,
                    rest_offset: [0.0; 3],
                    rest_rotation_quat: parent_rot.to_array(),
                    rest_scale: [1.0; 3],
                    visual: BoneVisual::Empty,
                },
                RigBoneSpec {
                    id: "helper".into(),
                    parent_index: Some(0),
                    rest_offset: [0.0; 3],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0; 3],
                    visual: BoneVisual::Empty,
                },
            ],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: LoopMode::Hold,
                art_tick_hz: 0,
                tracks: vec![],
            }],
            sockets: vec![],
            extensions: Some(RigExtensions {
                drivers: vec![RigDriverSpec {
                    id: "az_shift".into(),
                    scope: RigDriverScope::ViewRelative,
                    input: RigDriverInput::ViewAzimuthDeg {
                        reference_bone_index: 0,
                        front_axis: [0.0, -1.0, 0.0],
                        right_axis: [1.0, 0.0, 0.0],
                        zero_offset_deg: 0.0,
                        transition_deg: 15.0,
                    },
                    target: RigDriverTarget::BoneTrs { bone_index: 1 },
                    combine: RigDriverCombine::Exclusive,
                    samples: vec![
                        RigDriverSample {
                            input: 30.0,
                            value: RigDriverSampleValue::Trs {
                                translation: [1.0, 0.0, 0.0],
                                rotation_quat: Quat::from_rotation_z(0.0).to_array(),
                                scale: [1.0; 3],
                            },
                        },
                        RigDriverSample {
                            input: 60.0,
                            value: RigDriverSampleValue::Trs {
                                translation: [3.0, 0.0, 0.0],
                                rotation_quat: Quat::from_rotation_z(60f32.to_radians()).to_array(),
                                scale: [1.0; 3],
                            },
                        },
                    ],
                }],
                ..RigExtensions::default()
            }),
        };
        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "view_test".into(),
                title: "view test".into(),
                author: "".into(),
                description: "".into(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: vec![],
            bricks: vec![],
            cards: vec![],
            placed_cards: vec![],
            rigs: vec![rig],
            splines: vec![],
            actors: vec![SceneActorSpec {
                id: "a0".into(),
                role_tag: "entity".into(),
                rig_id: "r0".into(),
                initial_position: [0.0; 3],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 0,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: vec![],
            camera_presets: vec![CameraPreset {
                id: "front".into(),
                name: "Front".into(),
                target: [0.0; 3],
                yaw_rad: 0.0,
                pitch_rad: 0.0,
                ortho_height_voxels: 40.0,
            }],
            scroll_tour: vec![],
            surfels: vec![],
            surfel_bindings: vec![],
        };
        VoxletSimulation::new(bundle)
    }

    fn view(angle: f32) -> ViewSpec {
        ViewSpec {
            view_id: format!("cam-{angle}"),
            camera_version: 1,
            camera: CameraState {
                target: Vec3::ZERO,
                yaw_rad: angle.to_radians(),
                pitch_rad: 0.,
                ortho_height_voxels: 40.,
            },
            parallax_strength: 0.,
            lod_bias: 1.,
        }
    }

    #[test]
    fn alternate_cameras_use_the_frozen_pose_layer_before_view_corrections() {
        use voxlet_format::{BoneKeyframe, BoneTrack};
        let mut bundle = test_sim_with_view_driver(Quat::IDENTITY).bundle;
        let mut overlay = bundle.rigs[0].clips[0].clone();
        overlay.id = "lift".into();
        overlay.tracks.push(BoneTrack {
            bone_id: "helper".into(),
            keyframes: vec![BoneKeyframe {
                translation: [0., 0., 6.],
                ..Default::default()
            }],
        });
        bundle.rigs[0].clips.push(overlay);
        let mut sim = VoxletSimulation::new(bundle);
        sim.secondary_motion_enabled = false;
        sim.try_apply_packet(HostPacket::SetActorPoseLayer {
            actor_id: "a0".into(),
            layer: Some(crate::packet::ActorPoseLayer {
                root_bone_id: "helper".into(),
                clip_id: "lift".into(),
                weight: 0.5,
            }),
        })
        .unwrap();
        let frozen = sim.step_observed(50.);
        let main = sim.evaluated_main_view(&frozen).unwrap();
        assert_eq!(main.actors[0].bones[1].w_axis.z, 3.);
        sim.try_apply_packet(HostPacket::SetActorPoseLayer {
            actor_id: "a0".into(),
            layer: None,
        })
        .unwrap();
        let current = sim.peek_world();
        for angle in [0., 45., 60.] {
            let old = sim.evaluate_view(&frozen, &view(angle));
            let new = sim.evaluate_view(&current, &view(angle));
            let before = old.actors[0].bones[1].w_axis;
            let after = new.actors[0].bones[1].w_axis;
            assert_eq!(before.z, 3.);
            assert_eq!(after.z, 0.);
            assert_eq!(before.x, after.x);
            assert_eq!(old.frame_id, frozen.frame.frame_id);
        }
        assert_eq!(sim.time_ms, 50);

        sim.try_apply_packet(HostPacket::SetActorPoseLayers {
            actor_id: "a0".into(),
            layers: vec![crate::packet::TimedActorPoseLayer {
                root_bone_id: "helper".into(),
                clip_id: "lift".into(),
                weight: 1.,
                start_ms: Some(75),
            }],
        })
        .unwrap();
        let waiting = sim.peek_world();
        let active = sim.step_observed(50.);
        // The current clock is before activation. Each saved observation
        // still owns its original clock and its immutable layer selection.
        sim.reset_and_seek(25);
        for (sample, height) in [(&waiting, 0.), (&active, 6.)] {
            let alternate = sim.evaluate_view(sample, &view(45.));
            assert_eq!(alternate.actors[0].bones[1].w_axis.z, height);
        }
    }

    #[test]
    fn joint_release_is_sampled_from_the_frozen_frame_in_every_camera() {
        let mut sim = test_sim_with_view_driver(Quat::IDENTITY);
        sim.secondary_motion_enabled = false;
        let set = |joints| HostPacket::SetActorJointSprings {
            actor_id: "a0".into(),
            joints,
        };
        sim.try_apply_packet(set(vec![crate::packet::JointSpring {
            bone_id: "ref_bone".into(),
            axis: [0., 0., 1.],
            rest_deg: 0.,
            initial_deg: 20.,
            max_deg: 45.,
            frequency_hz: 3.,
            damping_ratio: 0.5,
            velocity_deg_s: 0.,
            start_ms: None,
        }]))
        .unwrap();
        let frozen = sim.step_observed(30.25);
        let reference = sim.evaluate_view(&frozen, &view(45.));
        let root = frozen.actors[0].bones[0];
        assert_ne!(root, glam::Mat4::IDENTITY);
        sim.try_apply_packet(set(vec![])).unwrap();
        sim.step(125.);
        let cursor = sim.control_cursor(1);
        for yaw in [45., 60., 30., 45.] {
            let actual = sim.evaluate_view(&frozen, &view(yaw));
            assert_eq!(actual.frame_id, frozen.frame.frame_id);
            assert_eq!(actual.actors[0].bones[0], root);
            assert_eq!(actual.actors[0].frame_remainder_ms, 0.25);
            if yaw == 45. {
                assert_eq!(actual.actors[0].bones, reference.actors[0].bones);
            }
        }
        assert_eq!(sim.control_cursor(1), cursor);
        assert_eq!(sim.time_ms, 155);
        assert_eq!(sim.actor_joint_springs("a0"), Some(vec![]));
    }

    #[test]
    fn view_rotation_preview_matches_the_saved_driver_and_preserves_other_actors() {
        use voxlet_format::{BoneKeyframe, BoneTrack};
        let mut bundle = test_sim_with_view_driver(Quat::IDENTITY).bundle;
        let rotation = |deg: f32| Quat::from_rotation_z(deg.to_radians()).to_array();
        bundle.rigs[0].clips[0].tracks.push(BoneTrack {
            bone_id: "helper".into(),
            keyframes: vec![BoneKeyframe {
                rotation_quat: rotation(10.),
                ..Default::default()
            }],
        });
        let mut peer = bundle.actors[0].clone();
        peer.id = "a1".into();
        bundle.actors.push(peer);
        let mut sim = VoxletSimulation::new(bundle.clone());
        let original = sim.step_observed(0.);
        let take = sim.capture_take(&original, "a0").unwrap();
        let key = &mut bundle.rigs[0].extensions.as_mut().unwrap().drivers[0].samples[1];
        let RigDriverSampleValue::Trs { rotation_quat, .. } = &mut key.value else {
            unreachable!()
        };
        // Add 5° to the existing 60° correction, on top of the clip's 10°.
        *rotation_quat = rotation(65.);
        let mut saved = VoxletSimulation::new(bundle);
        let loaded = saved.step_observed(0.);
        let edit = |input_deg, rotation_quat| HostPacket::SetViewRotationPreview {
            actor_id: "a0".into(),
            driver_id: "az_shift".into(),
            input_deg,
            rotation_quat,
        };
        sim.try_apply_packet(edit(60., Some(rotation(65.))))
            .unwrap();
        let preview = sim.step_observed(0.);
        assert_eq!(
            sim.capture_take(&preview, "a0").unwrap_err(),
            "previewActive"
        );
        assert!(sim.capture_take(&preview, "a1").is_ok());
        for yaw in [30., 45., 60., 65., 90.] {
            let camera = view(yaw);
            let trial = sim.evaluate_view(&preview, &camera);
            let before = sim.evaluate_view(&original, &camera);
            let expected = saved.evaluate_view(&loaded, &camera);
            let helper = trial.actors[0].bones[1];
            assert!(helper.abs_diff_eq(expected.actors[0].bones[1], 1e-5));
            assert_eq!(trial.actors[1].bones, before.actors[1].bones);
            if yaw == 60. {
                let expected_axis = Quat::from_array(rotation(75.)) * Vec3::X;
                assert!(helper
                    .transform_vector3(Vec3::X)
                    .abs_diff_eq(expected_axis, 1e-5));
            }
        }
        // A cancelled replay restores the preview. A successful one clears it.
        assert!(sim
            .replay_take("a0", &take, |_, _| Err("cancelled".into()))
            .is_err());
        assert!(sim.has_pose_preview());
        let restored = sim.replay_take("a0", &take, |_, _| Ok(())).unwrap();
        assert!(sim.capture_take(&restored, "a0").is_ok());
        assert_eq!(
            sim.evaluate_view(&restored, &view(60.)).actors[0].bones,
            sim.evaluate_view(&original, &view(60.)).actors[0].bones
        );
        assert_ne!(
            sim.evaluate_view(&restored, &view(60.)).actors[0].bones,
            sim.evaluate_view(&preview, &view(60.)).actors[0].bones
        );
    }

    #[test]
    fn view_rotation_preview_rejects_missing_keys_and_clears_only_the_matching_preview() {
        let mut sim = test_sim_with_view_driver(Quat::IDENTITY);
        let rotation = Some(Quat::from_rotation_z(0.3).to_array());
        let edit = |driver: &str, input_deg, rotation_quat| HostPacket::SetViewRotationPreview {
            actor_id: "a0".into(),
            driver_id: driver.into(),
            input_deg,
            rotation_quat,
        };
        let absolute = |rotation_quat| HostPacket::SetBonePreview {
            actor_id: "a0".into(),
            bone_id: "helper".into(),
            rotation_quat,
        };
        sim.try_apply_packet(edit("az_shift", 30., rotation))
            .unwrap();
        for invalid in [
            edit("az_shift", 45., rotation),
            edit("missing", 30., rotation),
            edit("az_shift", 30., Some([0.; 4])),
        ] {
            assert!(sim.validate_packet(&invalid).is_err());
            assert!(sim.try_apply_packet(invalid).is_err());
        }
        sim.try_apply_packet(absolute(None)).unwrap();
        sim.try_apply_packet(edit("az_shift", 60., None)).unwrap();
        assert!(sim.has_pose_preview());
        sim.try_apply_packet(edit("az_shift", 30., None)).unwrap();
        assert!(!sim.has_pose_preview());
        sim.try_apply_packet(edit("az_shift", 30., rotation))
            .unwrap();
        sim.try_apply_packet(absolute(rotation)).unwrap();
        sim.try_apply_packet(edit("az_shift", 30., None)).unwrap();
        let base = sim.step_observed(0.);
        let helper = sim.evaluate_view(&base, &view(60.)).actors[0].bones[1];
        assert!(helper
            .transform_vector3(Vec3::X)
            .abs_diff_eq(Quat::from_rotation_z(0.3) * Vec3::X, 1e-5));
        sim.try_apply_packet(edit("az_shift", 30., rotation))
            .unwrap();
        sim.seek_actor_time_ms("a0", "idle", 0).unwrap();
        assert!(!sim.has_pose_preview());
    }

    #[test]
    fn parent_rotation_preview_and_camera_restore_are_relative_to_the_logical_frame() {
        use voxlet_format::{
            DirectorCueSpec, DirectorTrigger, RigSocketSpec, SurfelAsset, SurfelRigBinding,
        };
        let mut bundle = test_sim_with_view_driver(Quat::IDENTITY).bundle;
        let rig = &mut bundle.rigs[0];
        let mut parent = rig.bones[0].clone();
        parent.id = "parent".into();
        parent.rest_rotation_quat = Quat::from_rotation_z(30f32.to_radians()).to_array();
        parent.rest_scale = [2., 1., 1.];
        rig.bones.insert(0, parent);
        rig.bones[1].parent_index = Some(0);
        rig.bones[2].parent_index = Some(1);
        let driver = &mut rig.extensions.as_mut().unwrap().drivers[0];
        driver.target = RigDriverTarget::BoneTrs { bone_index: 2 };
        if let RigDriverInput::ViewAzimuthDeg {
            reference_bone_index,
            ..
        } = &mut driver.input
        {
            *reference_bone_index = 1;
        }
        rig.sockets.push(RigSocketSpec {
            id: "anchor".into(),
            label: "Anchor".into(),
            bone_id: "helper".into(),
            category: String::new(),
            local_offset: [0.; 3],
            local_rotation_quat: Quat::IDENTITY.to_array(),
            local_scale: [1.; 3],
            default_part_id: None,
            allowed_parts: vec![],
            hides_bones: vec![],
        });
        bundle.surfels.push(SurfelAsset {
            id: "patch".into(),
            bounds_min: [0.; 3],
            bounds_max: [1.; 3],
            radius_scale: 1.,
            surface_area: 1.,
            points: vec![[0; 4]].into(),
            skin: None,
            lod_levels: vec![],
            outline_enabled: false,
            double_sided: true,
            unlit_shading: false,
            morph_table: None,
        });
        bundle.surfel_bindings.push(SurfelRigBinding {
            rig_id: rig.id.clone(),
            surfel_id: "patch".into(),
            root_bone_id: Some("helper".into()),
            inverse_bind_matrices: vec![],
        });
        bundle.director_cues.push(DirectorCueSpec {
            id: "event".into(),
            name: "Event".into(),
            actions: vec![],
            trigger: DirectorTrigger::TimeWindow {
                cycle_ms: 1000,
                start_ms: 0,
                peak_start_ms: 10,
                peak_end_ms: 300,
                end_ms: 400,
            },
        });
        let mut sim = VoxletSimulation::new(bundle);
        sim.secondary_motion_enabled = false;
        sim.drain_events(); // scene ready
        let base = sim.step_observed(50.);
        for angle in [75., -15., 75., -15., 75., -15.] {
            let copy = sim.evaluate_view(&base, &view(angle));
            let diag = &copy.diagnostics["a0"][0];
            assert!((diag.azimuth_deg.unwrap() - (angle - 30.)).abs() < 1e-3);
            assert_eq!(copy.frame.frame_id, base.frame.frame_id);
            assert_eq!(copy.actors[0].sockets, base.actors[0].sockets);
            // The empty socket has an identity offset on the driven helper.
            // Its visual transform tracks that bone, even before equipping a part.
            let socket = copy.actors[0].socket_transform(0).unwrap();
            assert!(socket
                .w_axis
                .abs_diff_eq(copy.actors[0].bones[2].w_axis, 1e-5));
            assert_eq!(
                socket.w_axis == base.actors[0].socket_transform(0).unwrap().w_axis,
                angle < 0.
            );
            assert_eq!(copy.actors[0].bones[1], base.actors[0].bones[1]);
            assert_eq!(
                copy.actors[0].bones[2] == base.actors[0].bones[2],
                angle < 0.
            );
        }
        assert_eq!(sim.time_ms, 50);
        assert_eq!(sim.drain_events().len(), 1);
        assert!(sim.drain_events().is_empty());
        sim.paused = true;
        sim.try_apply_packet(HostPacket::SetBonePreview {
            actor_id: "a0".into(),
            bone_id: "ref_bone".into(),
            rotation_quat: Some(Quat::from_rotation_z(20f32.to_radians()).to_array()),
        })
        .unwrap();
        let preview = sim.evaluate_rendered();
        let angle = |sample: &ObservedFrame, yaw| {
            sim.evaluate_view(sample, &view(yaw)).diagnostics["a0"][0]
                .azimuth_deg
                .unwrap()
        };
        assert!((angle(&preview, 75.) - 25.).abs() < 1e-3);
        assert!((angle(&preview, 95.) - 45.).abs() < 1e-3);
        assert!((angle(&base, 75.) - 45.).abs() < 1e-3);
        for a in [-179.9, 179.9, -180., 180.] {
            let sample = sim.evaluate_view(&preview, &view(50. + a));
            assert!(matches!(
                sample.diagnostics["a0"][0].coverage,
                ViewCoverage::Uncovered { .. }
            ));
            assert_eq!(sample.actors[0].bones, preview.actors[0].bones);
        }
        let mut overhead = view(95.);
        overhead.camera.pitch_rad = std::f32::consts::FRAC_PI_2;
        let top = sim.evaluate_view(&preview, &overhead);
        assert_eq!(top.diagnostics["a0"][0].azimuth_deg, None);
        let camera = |height| HostPacket::SetCamera {
            target: [1., 2., 3.],
            yaw_rad: 95f32.to_radians(),
            pitch_rad: 0.,
            ortho_height_voxels: height,
        };
        sim.apply_packet(HostPacket::SelectPreset { id: "front".into() });
        sim.try_apply_packet(camera(44.)).unwrap();
        assert!(sim.try_apply_packet(camera(0.)).is_err());
        let snap = sim.step(30.);
        assert_eq!(snap.camera.target, Vec3::new(1., 2., 3.));
        assert_eq!(snap.camera.ortho_height_voxels, 44.);
        assert_eq!(
            sim.evaluate_view(&preview, &view(95.))
                .frame
                .surfel_skin_matrices,
            snap.surfel_skin_matrices
        );
        assert_ne!(
            preview.frame.surfel_skin_matrices,
            snap.surfel_skin_matrices
        );
        assert_eq!(
            sim.evaluate_snapshot().surfel_skin_matrices,
            snap.surfel_skin_matrices
        );
    }

    #[test]
    fn declared_values_are_instance_scoped_and_clear_to_the_current_action() {
        use crate::ParamValueSource::*;
        use voxlet_format::{
            ClipExtensions, RigParamKind, RigParamSpec, ScalarKeyframe, ScalarParamTrack,
        };
        let mut bundle = test_sim_with_view_driver(Quat::IDENTITY).bundle;
        let rig = &mut bundle.rigs[0];
        let mut idle = rig.clips[0].clone();
        idle.id = "rest".into();
        rig.clips.push(idle);
        let ext = rig.extensions.as_mut().unwrap();
        ext.params = [
            ("turn", RigParamKind::Scalar),
            ("smile", RigParamKind::Bool),
        ]
        .map(|(name, kind)| RigParamSpec {
            id: name.into(),
            kind,
            min: 0.,
            max: 1.,
            unit: String::new(),
            default_value: if name == "turn" { 0.1 } else { 0. },
            allow_host: true,
            allow_action: true,
        })
        .to_vec();
        ext.clip_extensions.insert(
            "idle".into(),
            ClipExtensions {
                param_tracks: vec![ScalarParamTrack {
                    param_name: "turn".into(),
                    keyframes: vec![
                        ScalarKeyframe { t: 0., value: 0. },
                        ScalarKeyframe { t: 1., value: 1. },
                    ],
                }],
                ..ClipExtensions::default()
            },
        );
        for (i, scope) in [RigDriverScope::ActorPose, RigDriverScope::ActorShared]
            .into_iter()
            .enumerate()
        {
            ext.drivers.push(RigDriverSpec {
                id: format!("control{i}"),
                scope,
                input: RigDriverInput::Param {
                    param_index: i as u16,
                },
                target: RigDriverTarget::BoneAngle {
                    bone_index: i as u16,
                    axis: [0., 0., 1.],
                },
                combine: RigDriverCombine::Exclusive,
                samples: [0., 1.]
                    .map(|input| RigDriverSample {
                        input,
                        value: RigDriverSampleValue::Scalar { value: input * 90. },
                    })
                    .to_vec(),
            });
        }
        let mut other = bundle.actors[0].clone();
        other.id = "a1".into();
        bundle.actors.push(other);
        let mut sim = VoxletSimulation::new(bundle.clone());
        sim.secondary_motion_enabled = false;
        sim.paused = true;
        let set = |id: &str, name: &str, value| HostPacket::SetAgentParam {
            actor_id: id.into(),
            name: name.into(),
            value,
        };
        let get = |sim: &mut VoxletSimulation, id: &str| {
            let sample = sim.evaluate_rendered();
            let pose = sample.actor(id).unwrap();
            let p = &pose.resolved_params[0];
            (p.value, p.source, pose.bones.clone())
        };
        sim.seek_actor_time_ms("a0", "rest", 250).unwrap();
        assert_eq!(get(&mut sim, "a0").1, Default);
        sim.seek_actor_time_ms("a0", "idle", 250).unwrap();
        let sampled = get(&mut sim, "a0");
        assert_eq!((sampled.0, sampled.1), (0.25, ActionTrack));
        sim.try_apply_packet(set("*", "turn", 0.8)).unwrap();
        sim.try_apply_packet(set("a0", "turn", 0.)).unwrap();
        sim.try_apply_packet(set("a1", "smile", 1.)).unwrap();
        let zero = get(&mut sim, "a0");
        assert_eq!((zero.0, zero.1), (0., HostOverride));
        assert_ne!(zero.2, sampled.2);
        assert_eq!(get(&mut sim, "a1").0, 0.8);
        sim.try_apply_packet(set("a0", "unknown", 0.7)).unwrap();
        assert_eq!(sim.agent_param("a0", "unknown"), Some(0.7));
        assert_eq!(get(&mut sim, "a0"), zero);
        for bad in [
            set("*", "turn", 1.2),
            set("a0", "turn", f32::NAN),
            set("a0", "smile", 0.5),
        ] {
            assert!(sim.validate_packet(&bad).is_err());
            assert!(sim.try_apply_packet(bad).is_err());
            assert_eq!(get(&mut sim, "a0"), zero);
        }
        assert_eq!(sim.actor_param_diagnostics("a0").len(), 3);
        sim.seek_actor_time_ms("a0", "rest", 0).unwrap();
        assert_eq!(get(&mut sim, "a0").1, HostOverride);
        sim.seek_actor_time_ms("a0", "idle", 750).unwrap();
        sim.try_apply_packet(HostPacket::ClearAgentParam {
            actor_id: "a0".into(),
            name: "turn".into(),
        })
        .unwrap();
        let cleared = get(&mut sim, "a0");
        assert_eq!((cleared.0, cleared.1), (0.75, ActionTrack));
        sim.seek_actor_time_ms("a0", "idle", 750).unwrap();
        assert_eq!(get(&mut sim, "a0"), cleared);
        let mut removed = bundle.clone();
        removed.actors.pop();
        sim.reconcile_members(removed);
        sim.reconcile_members(bundle);
        assert_eq!(get(&mut sim, "a1").1, ActionTrack);
        assert_eq!(sim.actor_param_version("a1"), 0);
    }

    #[test]
    fn midpoint_45_deg_pan_invariance_and_read_only_order_symmetry() {
        let mut sim = test_sim_with_view_driver(Quat::IDENTITY);
        let base = sim.evaluate_rendered();
        let cam_front = CameraState {
            target: Vec3::ZERO,
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            ortho_height_voxels: 40.0,
        };
        let cam_panned = CameraState {
            target: Vec3::new(100.0, -50.0, 20.0),
            ..cam_front
        };
        let cam_45 = CameraState {
            yaw_rad: 45f32.to_radians(),
            ..cam_front
        };
        let cam_parallax = cam_45;

        let vf1 = sim.evaluate_view(
            &base,
            &ViewSpec {
                view_id: "front".into(),
                camera: cam_front,
                camera_version: 1,
                parallax_strength: 0.0,
                lod_bias: 1.0,
            },
        );
        let v_pan = sim.evaluate_view(
            &base,
            &ViewSpec {
                view_id: "pan".into(),
                camera: cam_panned,
                camera_version: 2,
                parallax_strength: 0.0,
                lod_bias: 1.0,
            },
        );
        assert_eq!(vf1.actors[0].bones[1], v_pan.actors[0].bones[1]);

        let vs = sim.evaluate_view(
            &base,
            &ViewSpec {
                view_id: "side45".into(),
                camera: cam_45,
                camera_version: 3,
                parallax_strength: 0.0,
                lod_bias: 1.0,
            },
        );
        assert_eq!(vs.frame_id, base.frame.frame_id);
        let helper_x = vs.actors[0].bones[1].w_axis.x;
        assert!(
            (helper_x - 2.0).abs() < 1e-3,
            "expected midpoint x=2.0, got {helper_x}"
        );

        let diag = &vs.diagnostics["a0"][0];
        assert_eq!(diag.coverage, ViewCoverage::Covered);
        assert!((diag.blend_weight.unwrap() - 0.5).abs() < 1e-3);

        // Front->Side->Front equals Side->Front->Side.
        let vf2 = sim.evaluate_view(
            &base,
            &ViewSpec {
                view_id: "front".into(),
                camera: cam_front,
                camera_version: 1,
                parallax_strength: 0.0,
                lod_bias: 1.0,
            },
        );
        assert_eq!(vf1.actors[0].bones[1], vf2.actors[0].bones[1]);

        // Parallax camera reports Uncovered and leaves base pose unchanged.
        let vp = sim.evaluate_view(
            &base,
            &ViewSpec {
                view_id: "parallax".into(),
                camera: cam_parallax,
                camera_version: 4,
                parallax_strength: 0.3,
                lod_bias: 1.0,
            },
        );
        assert!(matches!(
            vp.diagnostics["a0"][0].coverage,
            ViewCoverage::Uncovered { .. }
        ));
        assert_eq!(vp.actors[0].bones[1], base.actors[0].bones[1]);
    }
}
