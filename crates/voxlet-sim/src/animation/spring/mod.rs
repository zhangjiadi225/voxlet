//! A joint release has no external forces after its trigger. Solve the damped
//! oscillator directly at two adjacent fixed ticks so a seek never needs to
//! integrate backwards, replay the entire interval or borrow another view's state.
use crate::{
    packet::JointSpring, transport::MAX_EXACT_MS, PacketEffect, Reporter, VoxletSimulation,
};
use glam::{Quat, Vec3};
use std::{collections::HashMap, f64::consts::TAU, sync::Arc};

#[cfg(test)]
mod tests;

const STEP_MS: u64 = 5;
const NYQUIST_HZ: f32 = 500. / STEP_MS as f32;

#[derive(Debug, PartialEq)]
struct Joint {
    spec: JointSpring,
    axis: Vec3,
}

impl Joint {
    fn bind(mut spec: JointSpring, now: u64) -> Result<Self, String> {
        let start = *spec.start_ms.get_or_insert(now);
        if start > MAX_EXACT_MS {
            return Err("spring start_ms exceeds the exact clock range".into());
        }
        // Normalize in f64 so even very short or long finite axes are valid.
        let axis = Vec3::from_array(spec.axis)
            .as_dvec3()
            .try_normalize()
            .ok_or("spring axis must be finite and nonzero")?
            .as_vec3();
        if !(-180.0..=180.0).contains(&spec.rest_deg)
            || !(spec.max_deg > 0. && spec.max_deg <= 180.)
            || !spec.initial_deg.is_finite()
            || (spec.initial_deg - spec.rest_deg).abs() > spec.max_deg
        {
            return Err(format!(
                "invalid spring angle or travel on {}",
                spec.bone_id
            ));
        }
        if !(spec.frequency_hz > 0. && spec.frequency_hz < NYQUIST_HZ)
            || !spec.damping_ratio.is_finite()
            || spec.damping_ratio <= 0.
            || !spec.velocity_deg_s.is_finite()
        {
            return Err(format!("invalid spring response on {}", spec.bone_id));
        }
        Ok(Self { spec, axis })
    }

    /// Solve x'' + 2ζω x' + ω² x = 0 for the displacement from rest.
    fn displacement(&self, tick: u64) -> f64 {
        let x = f64::from(self.spec.initial_deg) - f64::from(self.spec.rest_deg);
        if tick == 0 {
            return x;
        }
        let time = tick as f64 * (STEP_MS as f64 / 1000.);
        let omega = TAU * f64::from(self.spec.frequency_hz);
        let ratio = f64::from(self.spec.damping_ratio);
        let velocity = f64::from(self.spec.velocity_deg_s);
        let decay = omega * ratio;
        if ratio > 1. {
            // Factor out the slow exponential to avoid overflow in cosh and
            // cancellation between nearly equal roots near critical damping.
            let root = (ratio * ratio - 1.).sqrt();
            let slow = omega / (ratio + root);
            let gap = 2. * omega * root;
            let response = -(-gap * time).exp_m1() / gap;
            (-slow * time).exp() * (x + (velocity + slow * x) * response)
        } else {
            let (cos, response) = if ratio == 1. {
                (1., time)
            } else {
                let rate = omega * (1. - ratio * ratio).sqrt();
                let (sin, cos) = (rate * time).sin_cos();
                (cos, sin / rate)
            };
            (-decay * time).exp() * (x * cos + (velocity + decay * x) * response)
        }
    }

    fn rotation_at(&self, scene_ms: u64) -> Option<Quat> {
        let elapsed = scene_ms.checked_sub(self.spec.start_ms?)?;
        let tick = elapsed / STEP_MS;
        let remainder = elapsed % STEP_MS;
        let mut offset = self.displacement(tick);
        if remainder != 0 {
            let mix = remainder as f64 / STEP_MS as f64;
            offset += (self.displacement(tick + 1) - offset) * mix;
        }
        let travel = f64::from(self.spec.max_deg);
        let angle = f64::from(self.spec.rest_deg) + offset.clamp(-travel, travel);
        (angle != 0.).then(|| Quat::from_axis_angle(self.axis, angle.to_radians() as f32))
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct BoundJointSprings {
    joints: Vec<Joint>,
    by_bone: Vec<Option<usize>>,
}

impl BoundJointSprings {
    pub(crate) fn specs(&self) -> Vec<JointSpring> {
        self.joints.iter().map(|joint| joint.spec.clone()).collect()
    }

    pub(crate) fn rotation_at(&self, bone: usize, scene_ms: u64) -> Option<Quat> {
        let index = self.by_bone.get(bone).copied().flatten()?;
        self.joints[index].rotation_at(scene_ms)
    }
}

impl VoxletSimulation {
    /// Resolved inputs in bone ID order. A known actor with no releases returns [].
    pub fn actor_joint_springs(&self, actor_id: &str) -> Option<Vec<JointSpring>> {
        let actor = &self.actors[*self.actor_lookup.get(actor_id)?];
        Some(
            actor
                .joint_springs
                .as_ref()
                .map(|joints| joints.specs())
                .unwrap_or_default(),
        )
    }

    pub(crate) fn joint_springs_target(
        &self,
        actor_id: &str,
        specs: &[JointSpring],
    ) -> Result<(usize, Option<Arc<BoundJointSprings>>), String> {
        let &idx = self
            .actor_lookup
            .get(actor_id)
            .filter(|_| actor_id != "*")
            .ok_or_else(|| format!("expected one known actor, got {actor_id}"))?;
        if specs.is_empty() {
            return Ok((idx, None));
        }
        let actor = &self.bundle.actors[idx];
        let &ri = self.rig_lookup.get(&actor.rig_id).ok_or("missing rig")?;
        let rig = &self.bundle.rigs[ri];
        if specs.len() > rig.bones.len() {
            return Err("joint springs require distinct bones".into());
        }
        let indices: HashMap<_, _> = rig
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        let mut by_bone = vec![None; rig.bones.len()];
        let mut joints = Vec::with_capacity(specs.len());
        let mut sorted = specs.to_vec();
        sorted.sort_unstable_by(|a, b| a.bone_id.cmp(&b.bone_id));
        for spec in sorted {
            let &bone = indices
                .get(spec.bone_id.as_str())
                .filter(|_| !spec.bone_id.trim().is_empty())
                .ok_or_else(|| format!("no bone {} on rig {}", spec.bone_id, rig.id))?;
            if by_bone[bone].replace(joints.len()).is_some() {
                return Err(format!("duplicate joint spring on {}", spec.bone_id));
            }
            joints.push(Joint::bind(spec, self.time_ms)?);
        }
        Ok((idx, Some(Arc::new(BoundJointSprings { joints, by_bone }))))
    }

    pub(crate) fn set_actor_joint_springs(
        &mut self,
        actor_id: &str,
        specs: &[JointSpring],
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let (idx, bound) = self.joint_springs_target(actor_id, specs)?;
        let slot = &mut self.actors[idx].joint_springs;
        let changed = *slot != bound;
        if changed {
            *slot = bound;
        }
        report.actor(actor_id, PacketEffect::changed(changed));
        Ok(())
    }
}
