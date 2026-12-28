use super::{Action, Document, MotionLink, Plan, Sensor};
use crate::entity::tracks::normalized;
use glam::{Affine3A, Quat, Vec3};
use voxlet_format::{BoneKeyframe, BoneTrack, EasingKind, ScalarKeyframe, ScalarParamTrack};

impl Action {
    pub(crate) fn bake_links(
        &self,
        doc: &Document,
        rep: &str,
        links: &[MotionLink],
        tracks: &mut Vec<BoneTrack>,
    ) -> Result<Vec<ScalarParamTrack>, String> {
        let mut plan = Plan::build(doc, self, rep, links)?;
        // Sample already-linearized curves, including the signed midpoints
        // of half turns. No dependency from the compiler back to simulation.
        let inputs: Vec<_> = plan
            .joints
            .iter()
            .map(|joint| {
                tracks
                    .iter()
                    .find(|t| t.bone_id == joint.name)
                    .map_or(&[][..], |track| track.keyframes.as_slice())
            })
            .collect();
        let mut world = vec![Affine3A::IDENTITY; plan.joints.len()];
        let mut follows = vec![Samples::new(); plan.joints.len()];
        let mut outputs = vec![Samples::new(); plan.probes.len()];

        for ms in 0..=self.duration_ms() {
            let t = normalized(ms, self.duration_ms());
            for &i in &plan.order {
                let joint = &plan.joints[i];
                let parent = joint.parent.map_or(Affine3A::IDENTITY, |p| world[p]);
                let (mut delta, rotation, scale) = pose(inputs[i], t);
                if let Some((source, anchor)) = joint.follow {
                    let goal = world[source.bone].transform_point3(source.local);
                    delta = parent.inverse().transform_point3(goal)
                        - joint.rest
                        - rotation * (scale * anchor);
                    follows[i].push_pose(BoneKeyframe {
                        t,
                        translation: delta.to_array(),
                        rotation_quat: rotation.to_array(),
                        scale: scale.to_array(),
                        easing: EasingKind::Linear,
                        ..Default::default()
                    });
                }
                world[i] = parent
                    * Affine3A::from_scale_rotation_translation(
                        scale,
                        rotation,
                        joint.rest + delta,
                    );
                if !world[i].is_finite() {
                    return Err(format!(
                        "{}: invalid motion link transform at {ms}ms",
                        joint.name
                    ));
                }
            }
            for (probe, output) in plan.probes.iter_mut().zip(&mut outputs) {
                let point = world[probe.source.bone].transform_point3(probe.source.local);
                let local = world[probe.target].inverse().transform_point3(point);
                if !local.is_finite() {
                    return Err(format!(
                        "{}: invalid contact coordinates at {ms}ms",
                        probe.param
                    ));
                }
                let value = match &mut probe.sensor {
                    Sensor::Distance { center, falloff } => {
                        let gap = local.distance(*center) - probe.radius;
                        if gap <= 0. {
                            1.
                        } else if *falloff > 0. {
                            (1. - gap / *falloff).max(0.)
                        } else {
                            0.
                        }
                    }
                    Sensor::Path(path) => path.sample(local, probe.radius),
                };
                output.push(ScalarKeyframe { t, value }, |k| (k.t, Vec3::splat(k.value)));
            }
        }
        for (
            joint,
            Samples {
                keys: keyframes, ..
            },
        ) in plan.joints.iter().zip(follows)
        {
            if keyframes.is_empty() {
                continue;
            }
            if let Some(track) = tracks.iter_mut().find(|t| t.bone_id == joint.name) {
                track.keyframes = keyframes;
            } else {
                tracks.push(BoneTrack {
                    bone_id: joint.name.to_owned(),
                    keyframes,
                });
            }
        }
        Ok(plan
            .probes
            .iter()
            .zip(outputs)
            .map(|(probe, output)| ScalarParamTrack {
                param_name: probe.param.to_owned(),
                keyframes: output.keys,
            })
            .collect())
    }
}

fn pose(keys: &[BoneKeyframe], t: f32) -> (Vec3, Quat, Vec3) {
    if keys.is_empty() {
        return (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
    }
    let rhs = keys.partition_point(|k| k.t < t);
    let a = &keys[rhs.saturating_sub(1)];
    let b = &keys[rhs.min(keys.len() - 1)];
    let rotation = Quat::from_array(a.rotation_quat).normalize();
    if a.t == b.t
        || (a.translation == b.translation
            && a.rotation_quat == b.rotation_quat
            && a.scale == b.scale)
    {
        return (a.translation.into(), rotation, a.scale.into());
    }
    let u = (t - a.t) / (b.t - a.t);
    (
        Vec3::from(a.translation).lerp(b.translation.into(), u),
        rotation
            .slerp(Quat::from_array(b.rotation_quat).normalize(), u)
            .normalize(),
        Vec3::from(a.scale).lerp(b.scale.into(), u),
    )
}

/// Collapse straight runs without accumulating error. The slope from the
/// last committed point must pass within tolerance of every skipped sample.
#[derive(Clone)]
struct Samples<T> {
    keys: Vec<T>,
    slopes: Option<(Vec3, Vec3)>,
}

impl Samples<BoneKeyframe> {
    fn push_pose(&mut self, key: BoneKeyframe) {
        // Rotation and scale can change the tip's position even along a
        // straight translation. Never reduce across such a change.
        if self
            .keys
            .last()
            .is_some_and(|k| k.rotation_quat != key.rotation_quat || k.scale != key.scale)
        {
            self.slopes = None;
            self.keys.push(key);
            return;
        }
        self.push(key, |k| (k.t, k.translation.into()));
    }
}

impl<T> Samples<T> {
    fn new() -> Self {
        Self {
            keys: Vec::new(),
            slopes: None,
        }
    }

    fn push(&mut self, key: T, point: impl Fn(&T) -> (f32, Vec3)) {
        const ERROR: Vec3 = Vec3::splat(1e-5);
        let Some(last) = self.keys.last() else {
            self.keys.push(key);
            return;
        };
        let mut origin = point(last);
        let (t, value) = point(&key);
        if let Some((lo, hi)) = self.slopes {
            let start = point(&self.keys[self.keys.len() - 2]);
            let slope = (value - start.1) / (t - start.0);
            if slope.cmpge(lo).all() && slope.cmple(hi).all() {
                self.keys.pop();
                origin = start;
            } else {
                self.slopes = None;
            }
        }
        let (lo, hi) = self.slopes.unwrap_or((Vec3::NEG_INFINITY, Vec3::INFINITY));
        let dt = t - origin.0;
        let dv = value - origin.1;
        self.slopes = Some((lo.max((dv - ERROR) / dt), hi.min((dv + ERROR) / dt)));
        self.keys.push(key);
    }
}
