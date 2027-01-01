//! The player divides by max(key spacing, 1e-6). A narrower interval
//! can therefore jump at its right key. Keep derivative estimates on one
//! side of such a jump without changing the actual playback response.
use super::{binding::Pin, ActorPose, Group, Input, Part, Prepared, Worlds};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use voxlet_format::{
    RigDriverInput, RigDriverSample, RigDriverScope, RigDriverSpec, RigDriverTarget, RigTemplate,
    VoxletWorldBundle,
};

#[derive(Clone, Copy, Debug)]
pub(in crate::shape_math::coordination) struct ParameterKnot {
    /// Index in the complete list of controls, including derived channels.
    pub axis: usize,
    pub input: f32,
    pub narrow_right: bool,
    pub discrete: bool,
}

fn narrow(a: &RigDriverSample, b: &RigDriverSample) -> bool {
    b.input - a.input < 1e-6 && a.value != b.value
}

pub(super) fn cuts(driver: &RigDriverSpec) -> Arc<[f32]> {
    if matches!(driver.target, RigDriverTarget::PartVisibility { .. }) {
        // The actual hidden state of the layer, mask or surface already
        // contributes a branch, even when the clip overrides its driver.
        return Arc::from([]);
    }
    driver
        .samples
        .windows(2)
        .filter(|w| narrow(&w[0], &w[1]))
        .map(|w| w[1].input)
        .collect()
}

pub(super) struct Curve<'a> {
    driver: &'a RigDriverSpec,
    axis: Option<usize>,
    cuts: Arc<[f32]>,
}

impl Curve<'_> {
    pub(super) fn work(&self) -> u64 {
        if self.cuts.is_empty() {
            0
        } else {
            2 + u64::from(self.cuts.len().ilog2())
        }
    }

    pub(super) fn append_branch(
        &self,
        pose: &ActorPose,
        angles: &BTreeMap<String, Option<f32>>,
        out: &mut Vec<String>,
    ) -> Result<(), String> {
        if self.cuts.is_empty() {
            return Ok(());
        }
        let x = match self.driver.input {
            RigDriverInput::Param { param_index } => {
                pose.resolved_params
                    .get(usize::from(param_index))
                    .ok_or("missing resolved driver input")?
                    .value
            }
            RigDriverInput::ViewAzimuthDeg { .. } => {
                let Some(&Some(angle)) = angles.get(&self.driver.id) else {
                    // View coverage failures have their own diagnostics.
                    return Ok(());
                };
                angle
            }
        };
        let side = self.cuts.partition_point(|&cut| cut <= x);
        out.push(format!("narrow:{}:{side}", self.driver.id));
        Ok(())
    }
}

impl Prepared<'_> {
    pub(in crate::shape_math::coordination) fn parameter_knots<'a>(
        &'a self,
    ) -> impl Iterator<Item = ParameterKnot> + 'a {
        let curves: &'a [Curve<'a>] = &self.curves;
        curves
            .iter()
            .filter_map(|c| Some((c.axis?, c.driver)))
            .flat_map(|(axis, driver)| {
                let discrete = matches!(driver.target, RigDriverTarget::PartVisibility { .. });
                let samples = &driver.samples;
                samples
                    .iter()
                    .enumerate()
                    .map(move |(i, sample)| ParameterKnot {
                        axis,
                        input: sample.input,
                        narrow_right: !discrete && i > 0 && narrow(&samples[i - 1], sample),
                        discrete,
                    })
            })
    }
}

#[derive(Default)]
struct Watch {
    joints: BTreeSet<usize>,
    visibility: BTreeSet<usize>,
    positions: BTreeSet<(usize, usize)>,
}

impl Watch {
    fn include_joint(&mut self, rig: &RigTemplate, mut bone: usize) -> Result<(), String> {
        while self.joints.insert(bone) {
            let joint = rig.bones.get(bone).ok_or("missing observed joint")?;
            let Some(parent) = joint.parent_index else {
                break;
            };
            bone = usize::from(parent);
        }
        Ok(())
    }

    fn affects(&self, target: &RigDriverTarget) -> bool {
        match *target {
            RigDriverTarget::BoneAngle { bone_index, .. }
            | RigDriverTarget::BoneTrs { bone_index } => {
                self.joints.contains(&usize::from(bone_index))
            }
            RigDriverTarget::PartVisibility { bone_index } => {
                self.visibility.contains(&usize::from(bone_index))
            }
            RigDriverTarget::MorphWeight {
                surfel_index,
                target_index,
            } => self
                .positions
                .contains(&(usize::from(surfel_index), usize::from(target_index))),
            RigDriverTarget::PartMaterial { .. } => false,
        }
    }

    fn include(
        &mut self,
        rig: &RigTemplate,
        world: &VoxletWorldBundle,
        part: &Part<'_>,
    ) -> Result<(), String> {
        if part.inactive || part.pins.iter().all(|(_, p)| matches!(p, Pin::Missing)) {
            return Ok(());
        }
        self.visibility.insert(part.bone);
        if let Some(mask) = rig
            .extensions
            .as_ref()
            .and_then(|e| e.live_layers.as_ref())
            .and_then(|v| {
                v.layers
                    .iter()
                    .find(|l| usize::from(l.bone_index) == part.bone)
            })
            .and_then(|l| l.mask_bone)
        {
            self.visibility.insert(usize::from(mask));
        }
        let Some((index, asset)) = part
            .surface
            .and_then(|m| m.surfel_id.as_ref())
            .and_then(|id| world.surfels.iter().enumerate().find(|(_, s)| &s.id == id))
        else {
            return self.include_joint(rig, part.bone);
        };
        self.positions
            .extend(part.position_targets.iter().map(|&i| (index, i)));
        let Some(skin) = &asset.skin else {
            return self.include_joint(rig, part.bone);
        };
        for (_, pin) in &part.pins {
            match pin {
                Pin::Missing => {}
                Pin::Joint(_) => self.include_joint(rig, part.bone)?,
                Pin::Particle(i) => {
                    let hit = asset
                        .unpack_skin_influence(*i)
                        .ok_or("missing watched skin weights")?;
                    for (joint, w) in hit.joints.into_iter().zip(hit.weights) {
                        if w > 0. {
                            let bone = *skin
                                .joint_palette
                                .get(usize::from(joint))
                                .ok_or("missing watched palette joint")?;
                            self.include_joint(rig, usize::from(bone))?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn bind<'a>(
    rig: &'a RigTemplate,
    world: &VoxletWorldBundle,
    group: &Group,
    parts: &[Part<'_>],
    inputs: &[Input],
    worlds: &mut Worlds,
) -> Result<Vec<Curve<'a>>, String> {
    let Some(ext) = &rig.extensions else {
        return Ok(Vec::new());
    };
    let mut watch = Watch::default();
    for part in parts {
        watch.include(rig, world, part)?;
    }
    // View corrections read the uncorrected reference bone. A second view
    // correction cannot feed that rotation back into the first one.
    let direct = ext
        .drivers
        .iter()
        .map(|d| watch.affects(&d.target))
        .collect::<Vec<_>>();
    if group.camera.is_some() {
        for (driver, &affected) in ext.drivers.iter().zip(&direct) {
            if affected {
                if let RigDriverInput::ViewAzimuthDeg {
                    reference_bone_index,
                    ..
                } = driver.input
                {
                    watch.include_joint(rig, usize::from(reference_bone_index))?;
                }
            }
        }
    }
    let mut curves = Vec::new();
    for (driver, affected) in ext.drivers.iter().zip(direct) {
        let relevant = if driver.scope == RigDriverScope::ViewRelative {
            group.camera.is_some() && affected
        } else {
            watch.affects(&driver.target)
        };
        if !relevant {
            continue;
        }
        let axis = match driver.input {
            RigDriverInput::Param { param_index } => {
                let Some(input) = inputs
                    .iter()
                    .find(|i| i.parameter == usize::from(param_index))
                else {
                    continue;
                };
                Some(input.axis)
            }
            RigDriverInput::ViewAzimuthDeg { .. } => None,
        };
        curves.push(Curve {
            driver,
            axis,
            cuts: worlds.cuts(&group.rep, driver)?,
        });
    }
    Ok(curves)
}
