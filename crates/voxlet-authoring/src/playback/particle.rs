//! Resolve a marker against the same address table, skin and draw matrices used
//! by the scene probes. Mesh vertices and array positions are not selectors.
use super::{ActorPose, Location, Marker, ObservedFrame};
use glam::{Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxlet_compiler::pipelines::surface::PartMap;
use voxlet_format::{RigTemplate, SurfelAsset, VoxletWorldBundle};
use voxlet_sim::EvaluatedSurfelInstance;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Particle {
    Point {
        patch: String,
        point_id: String,
    },
    Sample {
        patch: String,
        section: u32,
        uv: [f32; 2],
    },
}

impl Marker {
    pub(crate) fn from_hit(
        part: &str,
        patch: &str,
        point: Option<&str>,
        section: u32,
        uv: [f32; 2],
    ) -> Self {
        let patch = patch.to_owned();
        let particle = match point {
            Some(id) => Particle::Point {
                patch,
                point_id: id.to_owned(),
            },
            None => Particle::Sample { patch, section, uv },
        };
        Self {
            part: part.into(),
            anchor: None,
            particle: Some(particle),
        }
    }
}

impl Particle {
    pub(crate) fn resolve(&self, map: &PartMap) -> Result<usize, String> {
        let patch = match self {
            Self::Point { patch, .. } | Self::Sample { patch, .. } => patch,
        };
        let index = map
            .patches
            .iter()
            .position(|p| p == patch)
            .ok_or("unknown marker patch")?;
        let section = match self {
            Self::Point { point_id, .. } => {
                map.point_ids
                    .get(patch)
                    .and_then(|ids| ids.iter().position(|id| id == point_id))
                    .ok_or("unknown named particle")? as u32
            }
            Self::Sample { section, .. } => {
                if map.point_ids.contains_key(patch) {
                    return Err("raw particles require a point ID".into());
                }
                *section
            }
        };
        let mut hits = map.points.iter().enumerate().filter(|(_, a)| {
            a.patch as usize == index
                && a.section == section
                && match self {
                    Self::Point { .. } => true,
                    Self::Sample { uv, .. } => a.uv == *uv,
                }
        });
        let id = hits
            .next()
            .ok_or("particle erased or sample absent at this density")?
            .0;
        if hits.next().is_some() {
            return Err("ambiguous particle address".into());
        }
        Ok(id)
    }
}

pub(crate) fn matrices(
    frame: &ObservedFrame,
    draw: &EvaluatedSurfelInstance,
    pose: &ActorPose,
    asset: &SurfelAsset,
    map: &PartMap,
) -> Result<Vec<Mat4>, String> {
    if pose.actor_index != draw.actor_index as usize || map.points.len() != asset.point_count() {
        return Err("inconsistent particle draw provenance".into());
    }
    draw_matrices(frame, draw, asset)
}

pub(crate) fn draw_matrices(
    frame: &ObservedFrame,
    draw: &EvaluatedSurfelInstance,
    asset: &SurfelAsset,
) -> Result<Vec<Mat4>, String> {
    let count = asset.skin.as_ref().map_or(1, |s| s.joint_palette.len());
    if draw.is_skinned != asset.skin.is_some() || draw.matrix_count as usize != count {
        return Err("inconsistent particle draw provenance".into());
    }
    let start = draw.matrix_offset as usize;
    let rows = frame
        .frame
        .surfel_skin_matrices
        .get(start..start + count)
        .ok_or("invalid transform range")?;
    Ok(rows
        .iter()
        .map(|r| {
            Mat4::from_cols(
                Vec4::from(r[0]),
                Vec4::from(r[1]),
                Vec4::from(r[2]),
                Vec4::W,
            )
            .transpose()
        })
        .collect())
}

pub(crate) fn matrix(asset: &SurfelAsset, index: usize, mats: &[Mat4]) -> Result<Mat4, String> {
    if asset.skin.is_none() {
        return mats
            .first()
            .copied()
            .ok_or("missing rigid transform".into());
    }
    let influence = asset
        .unpack_skin_influence(index)
        .ok_or("missing particle skin")?;
    let mut result = Mat4::ZERO;
    for (joint, w) in influence.joints.into_iter().zip(influence.weights) {
        if w > 0. {
            result += *mats.get(joint as usize).ok_or("missing skin transform")? * w;
        }
    }
    Ok(result)
}

pub(crate) fn weights(
    asset: &SurfelAsset,
    index: usize,
    rig: &RigTemplate,
    part: &str,
) -> Result<BTreeMap<String, f32>, String> {
    let Some(skin) = &asset.skin else {
        return Ok(BTreeMap::from([(part.to_owned(), 1.)]));
    };
    let values = asset
        .unpack_skin_influence(index)
        .ok_or("missing particle weights")?;
    let mut weights = BTreeMap::new();
    for (joint, w) in values.joints.into_iter().zip(values.weights) {
        if w > 0. {
            let id = *skin
                .joint_palette
                .get(joint as usize)
                .ok_or("missing joint")?;
            let bone = rig.bones.get(id as usize).ok_or("missing joint bone")?;
            *weights.entry(bone.id.clone()).or_default() += w;
        }
    }
    Ok(weights)
}

/// One evaluated part shared between single-marker traces and batched queries.
/// A missing draw is distinct from an absent source address.
pub(crate) struct PartPose<'a> {
    pub rig: &'a RigTemplate,
    pub bone: Mat4,
    pub hidden: bool,
    pub draw: Option<Draw<'a>>,
}

pub(crate) struct Draw<'a> {
    pub asset: &'a SurfelAsset,
    pub morph_weights: &'a [f32],
    pub has_weight_ramp: bool,
    mats: Vec<Mat4>,
}

impl Draw<'_> {
    /// Position uses fixed packed influences. The ramp is a tangent correction.
    pub(crate) fn local_and_matrix(&self, index: usize) -> Result<(Vec3, Mat4), String> {
        let (local, _, _) = self
            .asset
            .eval_local_morphed(index, self.morph_weights)
            .ok_or("missing morphed point")?;
        Ok((Vec3::from(local), matrix(self.asset, index, &self.mats)?))
    }
}

pub(crate) fn evaluate_part<'a>(
    world: &'a VoxletWorldBundle,
    map: &PartMap,
    frame: &'a ObservedFrame,
    pose: &ActorPose,
    part: &str,
) -> Result<PartPose<'a>, String> {
    let rig = world
        .rigs
        .iter()
        .find(|r| r.id == pose.rig_id)
        .ok_or("missing evaluated rig")?;
    let i = rig
        .bones
        .iter()
        .position(|b| b.id == part)
        .ok_or("missing bone")?;
    let bone = *pose.bones.get(i).ok_or("missing evaluated pose")?;
    let mut result = PartPose {
        rig,
        bone,
        hidden: pose.hidden_bones.contains(&i),
        draw: None,
    };
    if let Some(id) = &map.surfel_id {
        let draws = frame
            .frame
            .surfel_instances
            .get(pose.surfels.clone())
            .ok_or("invalid draw range")?;
        let mut matching = draws.iter().filter(|draw| {
            world
                .surfels
                .get(draw.surfel_index as usize)
                .is_some_and(|s| s.id == *id)
        });
        let Some(inst) = matching.next() else {
            return Ok(result);
        };
        if matching.next().is_some() {
            return Err(format!("{part}: ambiguous particle draw"));
        }
        let asset = &world.surfels[inst.surfel_index as usize];
        let mats = matrices(frame, inst, pose, asset, map)?;
        if let Some(skin) = &asset.skin {
            let binding = world
                .surfel_bindings
                .iter()
                .find(|b| b.rig_id == rig.id && b.surfel_id == *id)
                .ok_or("missing skin binding")?;
            if binding.inverse_bind_matrices.len() != mats.len() {
                return Err("missing inverse bind matrices".into());
            }
            for ((&idx, m), ibm) in skin
                .joint_palette
                .iter()
                .zip(&mats)
                .zip(&binding.inverse_bind_matrices)
            {
                let joint = pose.bones.get(idx as usize).ok_or("missing skin bone")?;
                if *m != *joint * Mat4::from_cols_array(ibm) {
                    return Err(format!("{part}: wrong skin binding"));
                }
            }
        } else if mats.first() != Some(&bone) {
            return Err(format!("{part}: wrong rigid binding"));
        }
        let w_off = inst.morph_weight_offset as usize;
        let w_end = w_off.saturating_add(inst.morph_weight_count as usize);
        let morph_weights = frame
            .frame
            .surfel_morph_weights
            .get(w_off..w_end)
            .ok_or("invalid particle morph weight range")?;
        if morph_weights.len() != asset.morph_table.as_ref().map_or(0, |t| t.targets.len()) {
            return Err("inconsistent particle morph count".into());
        }
        result.draw = Some(Draw {
            asset,
            morph_weights,
            has_weight_ramp: inst.weight_ramp != Vec4::ZERO,
            mats,
        });
    }
    Ok(result)
}

pub(super) fn locate(
    world: &VoxletWorldBundle,
    map: &PartMap,
    frame: &ObservedFrame,
    pose: &ActorPose,
    marker: &Marker,
) -> Result<Location, String> {
    let part = &marker.part;
    let local = match &marker.anchor {
        Some(id) => map
            .anchors
            .get(id)
            .copied()
            .ok_or_else(|| format!("missing anchor {part}/{id}"))?,
        None => [0.; 3],
    };
    let evaluated = evaluate_part(world, map, frame, pose, part)?;
    let bone = evaluated.bone;
    let mut position = bone.transform_point3(Vec3::from(local));
    let mut count = 0;
    let mut influences = None;
    if let Some(draw) = evaluated.draw {
        if let Some(particle) = &marker.particle {
            let idx = particle.resolve(map)?;
            let (local, transform) = draw.local_and_matrix(idx)?;
            position = transform.transform_point3(local);
            influences = Some(weights(draw.asset, idx, evaluated.rig, part)?);
        }
        count = draw.asset.point_count();
    } else if map.surfel_id.is_some() {
        return Err(format!("{part}: no particle draw"));
    } else if marker.particle.is_some() {
        return Err(format!("{part}: no particle asset"));
    }
    if !position.is_finite() || !bone.inverse().is_finite() {
        return Err("singular or invalid pose".into());
    }
    Ok(Location {
        position: position.to_array(),
        visible_pixels: None,
        frame: None,
        image_id: None,
        bound_particles: Some(count),
        influences,
        units: "world",
        // Measure motion along the part's axes, even when a particular
        // sample blends its position with a second joint.
        basis: bone,
    })
}
