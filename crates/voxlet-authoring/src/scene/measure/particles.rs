use super::{Detail, Frame, SourceMap, Subject};
use glam::{Mat4, Vec3, Vec4};
use serde::Serialize;
use voxlet_compiler::pipelines::surface::{Address, PartMap};
use voxlet_format::SurfelAsset;

#[derive(Serialize)]
pub(super) struct Hit {
    pub position: [f32; 3],
    distance: f32,
    normal: [f32; 3],
    actor: String,
    part: String,
    patch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    point_id: Option<String>,
    section: u32,
    uv: [f32; 2],
    rgb: [u8; 3],
}

struct Disc<'a> {
    actor: &'a str,
    part: &'a str,
    patch: &'a str,
    address: &'a Address,
    map: &'a PartMap,
    rgb: [u8; 3],
    center: Vec3,
    u: Vec3,
    v: Vec3,
    double_sided: bool,
}

fn affine(rows: &[[f32; 4]; 3]) -> Mat4 {
    Mat4::from_cols(
        Vec4::from(rows[0]),
        Vec4::from(rows[1]),
        Vec4::from(rows[2]),
        Vec4::W,
    )
    .transpose()
}
fn matrix(asset: &SurfelAsset, index: usize, mats: &[Mat4]) -> Result<Mat4, String> {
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

impl Frame<'_> {
    fn discs(
        &self,
        filter: Option<&Subject>,
        mut visit: impl FnMut(Disc<'_>),
    ) -> Result<(), String> {
        if filter.is_some_and(|s| s.patch.is_some() && s.part.is_none()) {
            return Err("select a part before its patch".into());
        }
        let mut count = 0;
        for pose in &self.observed.actors {
            if filter.is_some_and(|s| s.actor != pose.actor_id) {
                continue;
            }
            let SourceMap::Surface { parts } = self.map(&pose.actor_id)? else {
                continue;
            };
            let frame = &self.observed.frame;
            for draw in frame
                .surfel_instances
                .get(pose.surfels.clone())
                .ok_or("invalid particle range")?
            {
                let asset = self
                    .scene
                    .world
                    .surfels
                    .get(draw.surfel_index as usize)
                    .ok_or("missing particle asset")?;
                let (part, map) = parts
                    .iter()
                    .find(|(_, m)| m.surfel_id.as_ref() == Some(&asset.id))
                    .ok_or("missing part attribution")?;
                if filter
                    .and_then(|s| s.part.as_ref())
                    .is_some_and(|p| p != part)
                {
                    continue;
                }
                if pose.actor_index != draw.actor_index as usize
                    || map.points.len() != asset.point_count()
                    || draw.is_skinned != asset.skin.is_some()
                {
                    return Err("inconsistent draw provenance".into());
                }
                let start = draw.matrix_offset as usize;
                let mats: Vec<_> = frame
                    .surfel_skin_matrices
                    .get(start..start + draw.matrix_count as usize)
                    .ok_or("invalid transform range")?
                    .iter()
                    .map(affine)
                    .collect();
                let tier = match self.detail {
                    Detail::Full => asset.lod_levels.last(),
                    Detail::Coarse => asset.lod_levels.first(),
                }
                .ok_or("missing detail tier")?;
                for (i, address) in map.points.iter().take(tier.count as usize).enumerate() {
                    let patch = map
                        .patches
                        .get(address.patch as usize)
                        .ok_or("missing patch attribution")?;
                    if filter
                        .and_then(|s| s.patch.as_ref())
                        .is_some_and(|p| p != patch)
                    {
                        continue;
                    }
                    let m = matrix(asset, i, &mats)?;
                    let point = asset.unpack_point(asset.points[i]);
                    let center = m.transform_point3(Vec3::from(point.pos));
                    let normal = Vec3::from(point.normal);
                    let tangent = normal.any_orthonormal_vector();
                    let radius = point.radius * tier.radius_multiplier;
                    let u = m.transform_vector3(tangent * radius);
                    let v = m.transform_vector3(normal.cross(tangent) * radius);
                    if !center.is_finite() || !u.is_finite() || !v.is_finite() {
                        return Err("nonfinite particle pose".into());
                    }
                    if u.cross(v).length_squared() == 0. {
                        continue;
                    }
                    count += 1;
                    visit(Disc {
                        actor: &pose.actor_id,
                        part,
                        patch,
                        address,
                        map,
                        rgb: point.rgb,
                        center,
                        u,
                        v,
                        double_sided: asset.double_sided,
                    });
                }
            }
        }
        if count == 0 {
            return Err("no evaluated 3D samples for this selection".into());
        }
        Ok(())
    }
    /// Project the posed ellipse, including the two transformed tangents.
    pub(super) fn span(&self, subject: &Subject, axis: Vec3) -> Result<[f32; 2], String> {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        self.discs(Some(subject), |d| {
            let center = d.center.dot(axis);
            let radius = axis.dot(d.u).hypot(axis.dot(d.v));
            lo = lo.min(center - radius);
            hi = hi.max(center + radius);
        })?;
        Ok([lo, hi])
    }

    /// Axis-aligned bounds include the entire transformed disc, not just its center.
    fn bounds(&self, subject: &Subject) -> Result<(Vec3, Vec3), String> {
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        self.discs(Some(subject), |d| {
            let radius = Vec3::new(d.u.x.hypot(d.v.x), d.u.y.hypot(d.v.y), d.u.z.hypot(d.v.z));
            lo = lo.min(d.center - radius);
            hi = hi.max(d.center + radius);
        })?;
        Ok((lo, hi))
    }

    /// Box separation proves a lower bound. Overlapping boxes alone cannot
    /// distinguish interpenetration from a part inside a hollow opening.
    pub(super) fn separation(&self, first: &Subject, second: &Subject) -> Result<Vec3, String> {
        let (a, b) = self.bounds(first)?;
        let (c, d) = self.bounds(second)?;
        Ok((a - d).max(c - b).max(Vec3::ZERO))
    }

    /// A support line can find contact above a penetrating foot. Only an
    /// upward-facing sheet counts. Picking uses the nearest forward intersection.
    pub(super) fn ray(
        &self,
        subject: Option<&Subject>,
        origin: Vec3,
        dir: Vec3,
        support: bool,
    ) -> Result<Option<Hit>, String> {
        let mut best = f32::INFINITY;
        let mut hit = None;
        self.discs(subject, |d| {
            let cross = d.u.cross(d.v);
            let normal = cross.normalize();
            let facing = dir.dot(normal);
            if facing.abs() < 1e-6 || ((support || !d.double_sided) && facing > 0.) {
                return;
            }
            let distance = (d.center - origin).dot(normal) / facing;
            if (!support && distance < 0.) || distance.abs() >= best {
                return;
            }
            let p = origin + dir * distance;
            let q = p - d.center;
            let x = q.cross(d.v).dot(cross);
            let y = d.u.cross(q).dot(cross);
            if x.hypot(y) > cross.length_squared() {
                return;
            }
            best = distance.abs();
            hit = Some(Hit {
                position: p.to_array(),
                distance,
                normal: normal.to_array(),
                actor: d.actor.into(),
                part: d.part.into(),
                patch: d.patch.into(),
                point_id: d.map.point_id(d.address).map(str::to_owned),
                section: d.address.section,
                uv: d.address.uv,
                rgb: d.rgb,
            });
        })?;
        Ok(hit)
    }
}
