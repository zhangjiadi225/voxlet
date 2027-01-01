//! Turn a local design into reversible updates of existing named samples.
//! A patch transform is not a joint transform. Never apply either twice.
use super::{one, Design};
use crate::{
    guard::Mutation,
    shape_math::{charge_edit_bytes, source, Target},
};
use glam::{DMat3, DVec3, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use voxlet_compiler::{
    entity::{Change, Document, Edit, Lock},
    pipelines::surface::Shape,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub source: Target,
    /// Part-local location of the design origin. No parent joint offset.
    pub origin: [f64; 3],
    pub right: [f64; 3],
    pub down: [f64; 3],
    #[serde(default = "one")]
    pub unit: f64,
    #[serde(default)]
    pub anchors: Vec<String>,
}

impl Surface {
    pub(super) fn propose(
        &self,
        doc: &Document,
        revision: &str,
        design: &Design,
        remaining: &mut usize,
    ) -> Result<(Value, Option<Mutation>), String> {
        let origin = source::vec(self.origin)?;
        let (right, down) = (source::unit(self.right)?, source::unit(self.down)?);
        if !self.unit.is_finite() || self.unit <= 0. || right.dot(down).abs() > 1e-6 {
            return Err(
                "form surface requires a positive unit and perpendicular right/down axes".into(),
            );
        }
        let front = down.cross(right).normalize();
        let basis = DMat3::from_cols(front.cross(down), down, front);
        let t = &self.source;
        let cloud = t.cloud(doc, revision)?;
        let anchors = source::sample_ids(&cloud.points, &self.anchors)?;
        let node = &cloud.model.nodes[&t.part];
        let patch = &node.patches[&t.patch];
        let Shape::Points { points } = &patch.shape else {
            return Err("form surface needs named source samples".into());
        };
        let rotation = patch.rotation();
        let inverse = rotation.as_dquat().normalize().conjugate();
        let mut samples = Vec::with_capacity(anchors.len());
        let mut ops = Vec::new();
        let mut min_j = f64::INFINITY;
        let mut max_j = 0_f64;
        let mut max_delta = 0_f64;
        let mut max_error = 0_f64;
        let mut worst = None;
        let (mut protected, mut transition) = (0usize, 0usize);
        for point in &cloud.points {
            let local = basis.transpose() * (point.p - origin) / self.unit;
            let sample = design
                .map(local)
                .map_err(|e| format!("{}: {e}", point.id))?;
            if sample.weight == 0. {
                protected += 1;
            } else if sample.weight < 1. {
                transition += 1;
            }
            let (to, map) = (sample.point, sample.jacobian);
            let determinant = map.determinant();
            min_j = min_j.min(determinant);
            max_j = max_j.max(determinant);
            let delta = basis * (to - local) * self.unit;
            let old = &points[point.id];
            let mut new = old.clone();
            if delta != DVec3::ZERO {
                new.pos = (DVec3::from(old.pos.map(f64::from)) + inverse * delta)
                    .as_vec3()
                    .to_array();
            }
            let jac = basis * map * basis.transpose();
            let (n, r) = point.mapped_disc(jac)?;
            let [minor, major] = point.tangent_axes(jac, r)?;
            let shortfall = (major - r).max(0.);
            if worst.as_ref().is_none_or(|(max, _)| shortfall > *max) {
                worst = Some((
                    shortfall,
                    json!({"point_id":point.id,"semi_axes":[minor,major],
                    "circular_radius":r,"aspect":(major/minor).max(1.),"major_shortfall":shortfall}),
                ));
            }
            if map != DMat3::IDENTITY {
                new.normal = (inverse * n).as_vec3().to_array();
                new.radius = r as f32;
            }
            // Remeasure at compiler precision, including the patch's origin.
            let actual = (Vec3::from(patch.center) + rotation * Vec3::from(new.pos)).as_dvec3();
            let error = actual.distance(point.p + delta);
            if !actual.is_finite() || !error.is_finite() {
                return Err(format!("{}: form exceeds source precision", point.id));
            }
            max_delta = max_delta.max(actual.distance(point.p));
            max_error = max_error.max(error);
            if anchors.contains(point.id) {
                samples.push(json!({"point_id":point.id,"from":point.p.to_array(),
                    "to":actual.to_array(),"radius":new.radius,"position_error":error}));
            }
            if new.pos == old.pos && new.normal == old.normal && new.radius == old.radius {
                continue;
            }
            charge_edit_bytes(
                remaining,
                size_of::<Edit>() + t.part.len() + t.patch.len() + point.id.len(),
            )?;
            ops.push(Edit {
                part: t.part.clone(),
                change: Change::UpdatePoint {
                    patch: t.patch.clone(),
                    point_id: point.id.into(),
                    point: new,
                },
            });
        }
        if !ops.is_empty() {
            source::unlocked(doc, &t.part, Lock::Shape)?;
            source::unlocked(doc, &t.part, Lock::Color)?;
        }
        let morphs: Vec<_> = cloud
            .model
            .morph_targets
            .iter()
            .filter_map(|(k, m)| (m.part == t.part).then_some(k))
            .collect();
        let report = json!({"kind":"surface","space":"part_local_rest","rep":t.rep,"part":t.part,
            "patch":t.patch,"selected":cloud.points.len(),"updated":ops.len(),
            "unselected_in_patch":points.len()-cloud.points.len(),
            "seams_checked":false,
            "attachment_core":protected,"attachment_transition":transition,
            "sampled_volume_ratio":[min_j,max_j],"max_displacement":max_delta,
            "max_position_error":max_error,"anchors":samples,"binding":node.binding,
            "worst_disc_shortfall":worst.map(|(_,v)|v),
            "unchanged_node_anchors":node.anchors.len(),"existing_morphs":morphs,
            "actions_to_review":doc.actions.len()
        });
        Ok((
            report,
            (!ops.is_empty()).then(|| Mutation {
                rep: t.rep.clone(),
                ops,
            }),
        ))
    }
}
