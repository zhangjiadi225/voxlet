//! Compare the full per-joint source against the actual playable track. Never
//! merge independent clocks into a uniform grid or discard a held jump.
use super::types::{
    AnimClipSamplingReport, AnimSamplePolicy, GlbAnimInterpolation, GlbAnimationClip,
};
use glam::{Mat4, Quat, Vec3};
use voxlet_format::{BoneKeyframe, BoneTrack, EasingKind, LoopMode, MotionClip3D, RigBoneSpec};

#[derive(Clone, Copy)]
struct Pose(Vec3, Quat, Vec3);

impl Pose {
    fn from(k: &BoneKeyframe) -> Self {
        Self(
            k.translation.into(),
            Quat::from_array(k.rotation_quat).normalize(),
            k.scale.into(),
        )
    }

    fn sample(track: &BoneTrack, t: f32) -> Self {
        let keys = &track.keyframes;
        let i = keys.partition_point(|k| k.t < t);
        if i == 0 || i == keys.len() || keys[i].t == t {
            return Self::from(&keys[i.min(keys.len() - 1)]);
        }
        let (a, b) = (&keys[i - 1], &keys[i]);
        let x = Self::from(a);
        if b.easing == EasingKind::StepHold {
            return x;
        }
        let y = Self::from(b);
        let u = (t - a.t) / (b.t - a.t);
        Self(
            x.0.lerp(y.0, u),
            x.1.slerp(y.1, u).normalize(),
            x.2.lerp(y.2, u),
        )
    }

    fn matrix(self, bone: &RigBoneSpec) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::from(bone.rest_scale) * self.2,
            Quat::from_array(bone.rest_rotation_quat) * self.1,
            Vec3::from(bone.rest_offset) + self.0,
        )
    }

    fn error(self, other: Self) -> [f32; 3] {
        let delta = self.1.inverse() * other.1;
        [
            (2. * delta.xyz().length().atan2(delta.w.abs())).to_degrees(),
            self.0.distance(other.0),
            (self.2 - other.2).abs().max_element(),
        ]
    }
}

fn probes(track: &BoneTrack) -> impl Iterator<Item = f32> + '_ {
    let keys = &track.keyframes;
    keys.windows(2)
        .flat_map(|p| [p[0].t, (p[0].t + p[1].t) * 0.5])
        .chain(keys.last().map(|k| k.t))
}

fn score([angle, pos, scale]: [f32; 3], units: f32, p: &AnimSamplePolicy) -> f32 {
    (angle / p.max_rotation_error_deg)
        .max(pos / (p.max_translation_error_ratio * units))
        .max(scale / p.max_scale_error)
}

fn reduce(source: &BoneTrack, units: f32, policy: &AnimSamplePolicy) -> BoneTrack {
    let all = &source.keyframes;
    if all.len() <= policy.max_keys_per_bone {
        return source.clone();
    }
    let mut track = BoneTrack {
        bone_id: source.bone_id.clone(),
        keyframes: vec![],
    };
    for (i, k) in all.iter().enumerate() {
        // Preserve both sides of every discontinuity, even when this alone
        // exceeds the budget. The report explicitly marks it unsatisfied.
        if i == 0
            || i + 1 == all.len()
            || k.easing == EasingKind::StepHold
            || all[i - 1].t.next_up() >= k.t
            || k.t.next_up() >= all[i + 1].t
        {
            track.keyframes.push(k.clone());
        }
    }
    while track.keyframes.len() < policy.max_keys_per_bone {
        let mut worst = 1.0;
        let mut key = None;
        for t in probes(source) {
            let value = score(
                Pose::sample(source, t).error(Pose::sample(&track, t)),
                units,
                policy,
            );
            if value > worst {
                worst = value;
                key = Some(t);
            }
        }
        let Some(t) = key else { break };
        if !insert(source, &mut track, t) {
            break;
        }
    }
    track
}

fn insert(source: &BoneTrack, target: &mut BoneTrack, t: f32) -> bool {
    let i = target.keyframes.partition_point(|k| k.t < t);
    if target.keyframes.get(i).is_some_and(|k| k.t == t) {
        return false;
    }
    let pose = Pose::sample(source, t);
    target.keyframes.insert(
        i,
        BoneKeyframe {
            t,
            translation: pose.0.to_array(),
            rotation_quat: pose.1.to_array(),
            scale: pose.2.to_array(),
            easing: EasingKind::Linear,
            ..Default::default()
        },
    );
    true
}

pub(super) fn adapt(
    bones: &[RigBoneSpec],
    tracks: &mut Vec<BoneTrack>,
    anim: &GlbAnimationClip,
    id: &str,
    scale: f32,
) -> AnimClipSamplingReport {
    let dur = anim.duration_sec.max(1.0 / 60.0);
    let policy = AnimSamplePolicy::default();
    let units = scale.max(1.0);
    let mut source = std::mem::take(tracks);
    let mut warnings = Vec::new();
    if anim
        .channels
        .iter()
        .any(|c| c.interpolation == GlbAnimInterpolation::CubicSpline)
    {
        warnings.push(
            "CUBICSPLINE tangents unavailable: coverage limited to decoded key values".into(),
        );
    }
    let mut times = Vec::new();
    for track in &mut source {
        // The engine holds the previous value at an exact interior StepHold key.
        // The glTF endpoint must already contain the new value. Make the one
        // representable interval across the discontinuity linear.
        for i in 1..track.keyframes.len() {
            let previous = track.keyframes[i - 1].t;
            let k = &mut track.keyframes[i];
            if previous >= k.t {
                warnings.push(format!(
                    "{}: timestamps collapsed at {:.9}s",
                    track.bone_id,
                    k.t * dur
                ));
            }
            if previous.next_up().next_up() >= k.t {
                k.easing = EasingKind::Linear;
            }
        }
        times.extend(probes(track));
        tracks.push(reduce(track, units, &policy));
    }
    times.sort_by(f32::total_cmp);
    times.dedup();
    let indices: Vec<_> = bones
        .iter()
        .map(|bone| source.iter().position(|t| t.bone_id == bone.id))
        .collect();
    let mut reference = vec![Mat4::IDENTITY; bones.len()];
    let mut actual = reference.clone();
    let mut contributions = vec![0.0; bones.len()];
    let mut clip = MotionClip3D {
        id: id.into(),
        duration_ms: (dur * 1000.).round().max(16.) as u32,
        mode: LoopMode::Once,
        art_tick_hz: 0,
        tracks: std::mem::take(tracks),
    };
    let mut report = AnimClipSamplingReport {
        clip_id: id.into(),
        source_keys: source.iter().map(|t| t.keyframes.len()).sum(),
        probe_count: times.len(),
        ..Default::default()
    };
    if (dur * 1000. - clip.duration_ms as f32).abs() > 0.001 {
        warnings.push(format!(
            "duration rounded from {dur}s to {}ms",
            clip.duration_ms
        ));
    }
    loop {
        let decoded = match voxlet_format::chunks::roundtrip_rig_clip(&clip) {
            Ok(decoded) => decoded,
            Err(e) => {
                warnings.push(format!("cannot verify encoded clip: {e}"));
                break;
            }
        };
        let mut worst = 0.0;
        let mut refine = None;
        report.max_rotation_error_deg = 0.;
        report.max_translation_error = 0.;
        report.max_scale_error = 0.;
        report.max_effector_world_error = 0.;
        for &t in &times {
            for (i, bone) in bones.iter().enumerate() {
                let (a, b) = if let Some(j) = indices[i] {
                    (
                        Pose::sample(&source[j], t),
                        Pose::sample(&decoded.tracks[j], t),
                    )
                } else {
                    let rest = Pose(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
                    (rest, rest)
                };
                let parent = bone.parent_index.map(usize::from);
                reference[i] = parent.map_or(Mat4::IDENTITY, |p| reference[p]) * a.matrix(bone);
                actual[i] = parent.map_or(Mat4::IDENTITY, |p| actual[p]) * b.matrix(bone);
                let world = reference[i].w_axis.distance(actual[i].w_axis);
                let errors = a.error(b);
                report.max_rotation_error_deg = report.max_rotation_error_deg.max(errors[0]);
                report.max_translation_error = report.max_translation_error.max(errors[1]);
                report.max_scale_error = report.max_scale_error.max(errors[2]);
                report.max_effector_world_error = report.max_effector_world_error.max(world);
                let local = score(errors, units, &policy);
                contributions[i] = local;
                let value = local.max(world / (units * policy.max_effector_world_error_ratio));
                if value > worst {
                    worst = value;
                    report.worst_bone = Some(bone.id.clone());
                    report.worst_time_sec = Some(t * dur);
                    refine = None;
                    if value > 1. {
                        let mut ancestor = Some(i);
                        let mut largest = 0.0;
                        while let Some(k) = ancestor {
                            if let Some(j) = indices[k] {
                                let keys = &clip.tracks[j].keyframes;
                                if contributions[k] > largest
                                    && keys.len() < policy.max_keys_per_bone
                                    && keys.binary_search_by(|key| key.t.total_cmp(&t)).is_err()
                                {
                                    largest = contributions[k];
                                    refine = Some((j, t));
                                }
                            }
                            ancestor = bones[k].parent_index.map(usize::from);
                        }
                    }
                }
            }
        }
        if let Some((j, t)) = refine {
            if insert(&source[j], &mut clip.tracks[j], t) {
                continue;
            }
        }
        if worst > 1.0 {
            warnings.push(format!(
                "tolerance unmet after decoding, key budget {} per bone",
                policy.max_keys_per_bone
            ));
        }
        break;
    }
    *tracks = clip.tracks;
    for track in tracks.iter() {
        if track.keyframes.len() > policy.max_keys_per_bone {
            warnings.push(format!(
                "{}: held keys exceed budget {}",
                track.bone_id, policy.max_keys_per_bone
            ));
        }
    }
    report.total_keys = tracks.iter().map(|t| t.keyframes.len()).sum();
    report.within_tolerance = warnings.is_empty();
    report.warnings = warnings;
    report
}

#[cfg(test)]
mod tests {
    use super::super::types::{GlbAnimChannel, GlbAnimProperty};
    use super::*;
    use voxlet_format::BoneVisual;

    #[test]
    fn short_plant_survives_reduction_on_a_long_chain_and_unmet_budgets_are_reported() {
        let mut bones: Vec<_> = (0..12)
            .map(|i: u16| RigBoneSpec {
                id: format!("bone{i}"),
                parent_index: i.checked_sub(1),
                rest_offset: [0., 1. / 12., 0.],
                rest_rotation_quat: Quat::IDENTITY.to_array(),
                rest_scale: [1.; 3],
                visual: BoneVisual::Empty,
            })
            .collect();
        let keys = |alternating: bool| {
            (0..=1000)
                .map(|i| {
                    let t = i as f32 / 1000.;
                    let high = if alternating {
                        i % 2 == 1
                    } else {
                        (247..=253).contains(&i)
                    };
                    BoneKeyframe {
                        t,
                        rotation_quat: Quat::from_rotation_z(if high { 0.5 } else { 0. })
                            .to_array(),
                        easing: EasingKind::Linear,
                        ..Default::default()
                    }
                })
                .collect()
        };
        let mut tracks = vec![BoneTrack {
            bone_id: "bone0".into(),
            keyframes: keys(false),
        }];
        let anim = GlbAnimationClip {
            name: "plant".into(),
            duration_sec: 1.,
            channels: vec![],
        };
        let report = adapt(&bones, &mut tracks, &anim, "plant", 1.);
        assert!(report.within_tolerance, "{report:?}");
        assert!(report.max_effector_world_error <= 0.003);
        assert!(report.total_keys <= 256);
        assert_eq!(report.probe_count, 2001);
        assert!(
            Pose::sample(&tracks[0], 0.250)
                .1
                .angle_between(Quat::from_rotation_z(0.5))
                < 0.001
        );
        // A 12x longer lever amplifies even irreducible rotation codec error.
        // Its decoded endpoint must fail the same absolute displacement budget.
        for bone in &mut bones {
            bone.rest_offset[1] = 1.;
        }
        tracks[0].keyframes = keys(false);
        let long = adapt(&bones, &mut tracks, &anim, "long-lever", 1.);
        assert!(!long.within_tolerance && long.max_effector_world_error > 0.003);
        assert_eq!(long.worst_bone.as_deref(), Some("bone11"));
        tracks[0].keyframes = keys(true);
        let report = adapt(&bones, &mut tracks, &anim, "alternating", 1.);
        assert!(!report.within_tolerance && !report.warnings.is_empty());
        assert!(report.worst_bone.is_some() && report.worst_time_sec.is_some());
    }

    #[test]
    fn stepped_source_changes_at_the_key_and_zero_scale_is_preserved() {
        use super::super::{anim::sample_surfel_tracks, types::GlbJointSpec};
        let joint = GlbJointSpec {
            node_idx: 7,
            name: "switch".into(),
            parent_joint_idx: None,
            rest_translation: [0.; 3],
            rest_rotation: Quat::IDENTITY.to_array(),
            rest_scale: [1.; 3],
            inverse_bind_matrix: Mat4::IDENTITY,
        };
        let anim = GlbAnimationClip {
            name: "toggle".into(),
            duration_sec: 1.,
            channels: vec![GlbAnimChannel {
                joint_node_idx: 7,
                property: GlbAnimProperty::Scale,
                interpolation: GlbAnimInterpolation::Step,
                times: vec![0., 0.25, 1.],
                values: vec![[1.; 4], [0.; 4], [1.; 4]],
            }],
        };
        let mut tracks = sample_surfel_tracks(
            &[joint],
            &["switch".into()],
            &[(7, 0)].into(),
            &[Vec3::ONE],
            &[false],
            &anim,
            1.,
        );
        let bone = RigBoneSpec {
            id: "switch".into(),
            parent_index: None,
            rest_offset: [0.; 3],
            rest_rotation_quat: Quat::IDENTITY.to_array(),
            rest_scale: [1.; 3],
            visual: BoneVisual::Empty,
        };
        let report = adapt(&[bone], &mut tracks, &anim, "toggle", 1.);
        assert!(report.within_tolerance, "{report:?}");
        assert_eq!(Pose::sample(&tracks[0], 0.25_f32.next_down()).2, Vec3::ONE);
        assert_eq!(Pose::sample(&tracks[0], 0.25).2, Vec3::ZERO);
        assert_eq!(Pose::sample(&tracks[0], 0.9).2, Vec3::ZERO);
        assert_eq!(Pose::sample(&tracks[0], 1.).2, Vec3::ONE);
    }
}
