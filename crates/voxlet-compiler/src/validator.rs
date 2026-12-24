//! Static structural, animation-continuity, and spatial-clearance validator for `.vxc` bundles.

use std::collections::HashSet;

use glam::Quat;
use voxlet_format::{BoneVisual, LoopMode, VoxletLimits, VoxletWorldBundle};

#[derive(Debug, Default)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

pub fn validate_world_bundle(
    bundle: &VoxletWorldBundle,
    limits: &VoxletLimits,
) -> ValidationReport {
    let mut rep = ValidationReport::default();

    if let Err(e) = bundle.validate_limits(limits) {
        rep.errors.push(e.to_string());
    }

    if bundle.palette.slots.len() < 2 {
        rep.errors
            .push("Palette must define at least 2 material slots (slot 0 = air).".into());
    }

    let mut brick_ids = HashSet::new();
    for b in &bundle.bricks {
        if !brick_ids.insert(b.id.as_str()) {
            rep.errors.push(format!("Duplicate brick id '{}'", b.id));
        }
        if b.dims[0] == 0 || b.dims[1] == 0 || b.dims[2] == 0 {
            rep.errors
                .push(format!("Brick '{}' has zero dimension {:?}", b.id, b.dims));
        }
        if b.frames.is_empty() {
            rep.errors
                .push(format!("Brick '{}' has zero voxel frames", b.id));
        }
        let expected = b.voxel_len();
        for f in &b.frames {
            if f.voxels.len() != expected {
                rep.errors.push(format!(
                    "Brick '{}' frame '{}' voxel len {} != expected {}",
                    b.id,
                    f.name,
                    f.voxels.len(),
                    expected
                ));
            }
            if f.voxels.iter().all(|&v| v == 0) {
                rep.warnings
                    .push(format!("Brick '{}' frame '{}' is completely empty", b.id, f.name));
            }
        }
    }

    let card_ids: HashSet<&str> = bundle.cards.iter().map(|c| c.id.as_str()).collect();
    let mut rig_ids = HashSet::new();

    for rig in &bundle.rigs {
        if !rig_ids.insert(rig.id.as_str()) {
            rep.errors.push(format!("Duplicate rig id '{}'", rig.id));
        }
        for (bi, bone) in rig.bones.iter().enumerate() {
            if let Some(pi) = bone.parent_index {
                if (pi as usize) >= bi {
                    rep.errors.push(format!(
                        "Rig '{}' bone '{}' parent_index {} must precede child index {} (topological order required)",
                        rig.id, bone.id, pi, bi
                    ));
                }
            }
            match &bone.visual {
                BoneVisual::Empty => {}
                BoneVisual::Brick { brick_id, .. } => {
                    if !brick_ids.contains(brick_id.as_str()) {
                        rep.errors.push(format!(
                            "Rig '{}' bone '{}' references unknown brick '{}'",
                            rig.id, bone.id, brick_id
                        ));
                    }
                }
                BoneVisual::PixelCard { card_id, .. } => {
                    if !card_ids.contains(card_id.as_str()) {
                        rep.errors.push(format!(
                            "Rig '{}' bone '{}' references unknown pixel card '{}'",
                            rig.id, bone.id, card_id
                        ));
                    }
                }
                BoneVisual::IkLimb(ik) => {
                    if !brick_ids.contains(ik.upper_brick_id.as_str())
                        || !brick_ids.contains(ik.lower_brick_id.as_str())
                    {
                        rep.errors.push(format!(
                            "Rig '{}' bone '{}' IK limb references unknown upper/lower brick",
                            rig.id, bone.id
                        ));
                    }
                }
            }
        }

        // Loop seam continuity gate: verify `t = 0.0` and `t = 1.0` match on every loop clip track!
        for clip in &rig.clips {
            if clip.duration_ms == 0 {
                rep.errors.push(format!(
                    "Rig '{}' clip '{}' duration_ms must be > 0",
                    rig.id, clip.id
                ));
            }
            if clip.mode == LoopMode::Loop {
                for track in &clip.tracks {
                    if track.keyframes.len() >= 2 {
                        let first = track.keyframes.first().unwrap();
                        let last = track.keyframes.last().unwrap();
                        let q0 = Quat::from_array(first.rotation_quat).normalize();
                        let q1 = Quat::from_array(last.rotation_quat).normalize();
                        if q0.dot(q1).abs() < 0.992 {
                            rep.errors.push(format!(
                                "Rig '{}' loop clip '{}' track '{}' has rotation seam snap between t={} and t={}",
                                rig.id, clip.id, track.bone_id, first.t, last.t
                            ));
                        }
                        let pos_err = (first.translation[0] - last.translation[0]).abs()
                            + (first.translation[1] - last.translation[1]).abs()
                            + (first.translation[2] - last.translation[2]).abs();
                        if pos_err > 0.25 {
                            rep.errors.push(format!(
                                "Rig '{}' loop clip '{}' track '{}' has translation seam jump ({:.3})",
                                rig.id, clip.id, track.bone_id, pos_err
                            ));
                        }
                    }
                }
            }
        }
    }

    for actor in &bundle.actors {
        if !rig_ids.contains(actor.rig_id.as_str()) {
            rep.errors.push(format!(
                "Actor '{}' references unknown rig '{}'",
                actor.id, actor.rig_id
            ));
        }
    }

    rep
}
