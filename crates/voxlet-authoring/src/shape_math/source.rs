//! Resolve raw source identities before any local geometry operation.
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use voxlet_compiler::{
    entity::{Document, Lock, Representation},
    pipelines::surface::{Patch, PointSelection, Shape, SurfaceModel},
};
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub rep: String,
    pub part: String,
    pub patch: String,
    pub region: Region,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Region {
    All {},
    Points { ids: Vec<String> },
    Selection { selection: PointSelection },
    Neighborhood { seed: String, radius: f32 },
}

pub(super) fn surface<'a>(
    doc: &'a Document,
    rep: &str,
    part: &str,
) -> Result<&'a SurfaceModel, String> {
    let Some(Representation::Surface(model)) = doc.representations.get(rep) else {
        return Err(format!("{rep}: expected a surface representation"));
    };
    if !doc.parts.contains_key(part) || !model.nodes.contains_key(part) {
        return Err(format!("{rep}: unknown surface part {part}"));
    }
    Ok(model)
}

pub(super) fn unlocked(doc: &Document, part: &str, field: Lock) -> Result<(), String> {
    if doc
        .parts
        .get(part)
        .ok_or("unknown part")?
        .locked
        .contains(&field)
    {
        return Err(format!("{part}: locked {field:?}"));
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct Point<'a> {
    pub patch: &'a str,
    pub id: &'a str,
    pub p: DVec3,
    pub n: DVec3,
    pub source_oct: [u8; 2],
    pub radius: f64,
}

impl Point<'_> {
    /// Principal semi-axes of the mapped tangent disc, even when the
    /// equivalent circular disc conceals an extreme directional stretch.
    pub(super) fn tangent_axes(&self, jac: glam::DMat3, radius: f64) -> Result<[f64; 2], String> {
        let x = self.n.any_orthonormal_vector();
        let y = self.n.cross(x);
        let (u, v) = (jac * x, jac * y);
        let (uu, vv) = (u.length_squared(), v.length_squared());
        let major = ((uu + vv + (uu - vv).hypot(2. * u.dot(v))) * 0.5).sqrt() * self.radius;
        let minor = radius * (radius / major);
        if !(minor > 0. && (major / minor).is_finite()) {
            return Err(format!("{}: invalid tangent stretches", self.id));
        }
        Ok([minor, major])
    }

    pub(super) fn mapped_disc(&self, jac: glam::DMat3) -> Result<(DVec3, f64), String> {
        map_disc(self.id, self.n, self.radius, jac)
    }
}

/// The cofactor maps an oriented unit area. Represent the transformed
/// tangent ellipse by a disc of equal area in both static and posed edits.
pub(crate) fn map_disc(
    id: &str,
    n: DVec3,
    source_radius: f64,
    jac: glam::DMat3,
) -> Result<(DVec3, f64), String> {
    let area_normal = glam::DMat3::from_cols(
        jac.y_axis.cross(jac.z_axis),
        jac.z_axis.cross(jac.x_axis),
        jac.x_axis.cross(jac.y_axis),
    ) * n;
    let radius = source_radius * area_normal.length().sqrt();
    let normal = area_normal
        .try_normalize()
        .ok_or("degenerate tangent plane")?;
    if !(radius as f32).is_finite() || radius as f32 <= 0. {
        return Err(format!("{id}: invalid disc radius"));
    }
    Ok((normal, radius))
}

pub(super) struct Cloud<'a> {
    pub model: &'a SurfaceModel,
    pub points: Vec<Point<'a>>,
}

pub(crate) const NEIGHBOR_CANDIDATES: usize = 64_000_000;

impl Target {
    fn names(
        &self,
        revision: &str,
        patch: &Patch,
        candidates: &mut usize,
    ) -> Result<Option<BTreeSet<String>>, String> {
        Ok(Some(match &self.region {
            Region::All {} => return Ok(None),
            Region::Selection { selection } => {
                selection.names_at(revision, &self.rep, &self.part, &self.patch, patch)?
            }
            Region::Points { ids } => {
                let mut names = BTreeSet::new();
                for id in ids {
                    if !names.insert(id.clone()) || !patch.point(id)?.1 {
                        return Err(format!("duplicate or erased point {id}"));
                    }
                }
                names
            }
            Region::Neighborhood { seed, radius } => {
                let mut names = BTreeSet::new();
                patch.visit_neighborhood(seed, *radius, candidates, |name| {
                    names.insert(name.to_owned());
                })?;
                names
            }
        }))
    }

    /// Use the same part-local space as Node::sample and the sparse morph table.
    /// Offsets to the parent joint are deliberately *not* added here.
    pub(super) fn cloud<'a>(&self, doc: &'a Document, revision: &str) -> Result<Cloud<'a>, String> {
        let mut remaining = NEIGHBOR_CANDIDATES;
        self.cloud_with_budget(doc, revision, &mut remaining)
    }

    pub(super) fn cloud_with_budget<'a>(
        &self,
        doc: &'a Document,
        revision: &str,
        candidates: &mut usize,
    ) -> Result<Cloud<'a>, String> {
        let model = surface(doc, &self.rep, &self.part)?;
        let (patch_name, patch) = model.nodes[&self.part]
            .patches
            .get_key_value(&self.patch)
            .ok_or("missing patch")?;
        let Shape::Points { points } = &patch.shape else {
            return Err("expected named source points, not a generated primitive".into());
        };
        let count = points.len();
        if count > VoxletLimits::default().max_surfel_points_per_asset {
            return Err("patch exceeds the point budget".into());
        }
        let ids = self.names(revision, patch, candidates)?;
        let center = Vec3::from(patch.center);
        let rotation = patch.rotation();
        let mut result = Vec::new();
        for (id, pt) in points {
            if ids.as_ref().is_some_and(|set| !set.contains(id)) {
                continue;
            }
            if !patch.strokes.is_empty() && !patch.point(id)?.1 {
                continue;
            }
            // Match the compiler's f32 placement before widening for the solver.
            let p = (center + rotation * Vec3::from(pt.pos)).as_dvec3();
            let normal = Vec3::from(pt.normal)
                .try_normalize()
                .ok_or_else(|| format!("{id}: invalid source normal"))?;
            let raw = rotation * normal;
            let source_oct = voxlet_format::encode_octahedral_normal(raw.to_array());
            let n = raw
                .as_dvec3()
                .try_normalize()
                .ok_or_else(|| format!("{id}: invalid source normal"))?;
            if !p.is_finite() || !pt.radius.is_finite() || pt.radius <= 0. {
                return Err(format!("{id}: invalid source geometry"));
            }
            result.push(Point {
                patch: patch_name,
                id,
                p,
                n,
                source_oct,
                radius: pt.radius.into(),
            });
        }
        if result.is_empty() {
            return Err("no unerased points in source selection".into());
        }
        Ok(Cloud {
            model,
            points: result,
        })
    }
}

pub(super) fn vec(v: [f64; 3]) -> Result<DVec3, String> {
    let p = DVec3::from(v);
    if !p.is_finite() {
        return Err("expected finite local coordinates".into());
    }
    Ok(p)
}

pub(super) fn unit(v: [f64; 3]) -> Result<DVec3, String> {
    vec(v)?
        .try_normalize()
        .ok_or_else(|| "expected a nonzero axis".into())
}

pub(super) fn sample_ids<'a>(
    points: &[Point<'a>],
    ids: &[String],
) -> Result<BTreeSet<&'a str>, String> {
    let mut result = BTreeSet::new();
    for id in ids {
        let i = points
            .binary_search_by(|p| p.id.cmp(id.as_str()))
            .map_err(|_| format!("{id}: outside the selected points"))?;
        if !result.insert(points[i].id) {
            return Err(format!("{id}: repeated anchor"));
        }
    }
    Ok(result)
}
