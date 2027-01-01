mod region;
pub use region::Region;

use super::{Detail, Frame, SourceMap, Subject};
use crate::playback::particle::{matrices, matrix};
use glam::Vec3;
use serde::Serialize;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};
use voxlet_compiler::pipelines::surface::PartMap;
use voxlet_format::{SurfelAsset, VoxletLimits};
use voxlet_sim::observation::ActorPose;

#[derive(Serialize)]
pub(crate) struct Hit {
    pub position: [f32; 3],
    distance: f32,
    normal: [f32; 3],
    actor: String,
    pub(crate) part: String,
    pub(crate) patch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) point_id: Option<String>,
    section: u32,
    uv: [f32; 2],
    pub(crate) rgb: [u8; 3],
}

impl Hit {
    pub(super) fn marker(&self) -> super::Marker {
        super::Marker::from_hit(
            &self.part,
            &self.patch,
            self.point_id.as_deref(),
            self.section,
            self.uv,
        )
    }
}

#[derive(Default)]
pub(super) struct Cache {
    draws: RefCell<BTreeMap<usize, Rc<Cloud>>>,
    retained: Cell<usize>,
}

struct Sample {
    index: u32,
    center: Vec3,
    u: Vec3,
    v: Vec3,
    rgb: [u8; 3],
}

#[derive(Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        }
    }
}
impl Bounds {
    fn include(&mut self, other: Self) {
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }

    /// Conservative line/box test. The support line can go backwards.
    fn intersects(self, origin: Vec3, dir: Vec3, support: bool) -> bool {
        let mut lo = if support { f32::NEG_INFINITY } else { 0. };
        let mut hi = f32::INFINITY;
        for j in 0..3 {
            let pad = 8.
                * f32::EPSILON
                * self.min[j]
                    .abs()
                    .max(self.max[j].abs())
                    .max(origin[j].abs())
                    .max(1.);
            let a = self.min[j] - origin[j] - pad;
            let b = self.max[j] - origin[j] + pad;
            if dir[j] == 0. {
                if a > 0. || b < 0. {
                    return false;
                }
            } else {
                let (u, v) = (a / dir[j], b / dir[j]);
                lo = lo.max(u.min(v));
                hi = hi.min(u.max(v));
            }
        }
        lo <= hi
    }
}

#[derive(Default)]
struct Cloud {
    samples: Vec<Sample>,
    bounds: Bounds,
    patches: BTreeMap<u32, Bounds>,
}

struct Selection<'a, 'cloud> {
    actor: &'a str,
    part: &'a str,
    map: &'a PartMap,
    double_sided: bool,
    cloud: &'cloud Cloud,
    patch: Option<u32>,
    bounds: Bounds,
}

impl Selection<'_, '_> {
    fn samples(&self) -> impl Iterator<Item = &Sample> {
        self.cloud.samples.iter().filter(|s| {
            self.patch
                .is_none_or(|p| self.map.points[s.index as usize].patch == p)
        })
    }
}

impl Frame<'_> {
    /// Draw indices belong to exactly one observed pose, detail and camera.
    /// Retain at most the engine's frame budget even for instanced scenes.
    fn cloud(
        &self,
        index: usize,
        pose: &ActorPose,
        asset: &SurfelAsset,
        map: &PartMap,
    ) -> Result<Rc<Cloud>, String> {
        if let Some(cloud) = self.geometry.draws.borrow().get(&index) {
            return Ok(Rc::clone(cloud));
        }
        let draw = &self.observed.frame.surfel_instances[index];
        let mats = matrices(self.observed, draw, pose, asset, map)?;
        let tier = match self.detail {
            Detail::Full => asset.lod_levels.last(),
            Detail::Coarse => asset.lod_levels.first(),
        }
        .ok_or("missing detail tier")?;
        let n = tier.count as usize;
        let mut cloud = Cloud {
            samples: Vec::with_capacity(n),
            ..Default::default()
        };
        let w_off = draw.morph_weight_offset as usize;
        let w_end = w_off.saturating_add(draw.morph_weight_count as usize);
        let morph_weights = self
            .observed
            .frame
            .surfel_morph_weights
            .get(w_off..w_end)
            .unwrap_or(&[]);
        for (i, address) in map
            .points
            .get(..n)
            .ok_or("incomplete particle tier")?
            .iter()
            .enumerate()
        {
            if address.patch as usize >= map.patches.len() {
                return Err("missing patch attribution".into());
            }
            let m = matrix(asset, i, &mats)?;
            let point = asset.unpack_point(asset.points[i]);
            let (morphed_pos, morphed_norm, morphed_radius) = asset
                .eval_local_morphed(i, morph_weights)
                .ok_or("missing morphed point")?;
            let local = Vec3::from(morphed_pos);
            let center = m.transform_point3(local);
            let normal = Vec3::from(morphed_norm);
            let tangent = normal.any_orthonormal_vector();
            let radius = morphed_radius * tier.radius_multiplier;
            let mut u = m.transform_vector3(tangent * radius);
            let mut v = m.transform_vector3(normal.cross(tangent) * radius);
            if draw.weight_ramp != glam::Vec4::ZERO {
                let [parent, child] = mats.as_slice() else {
                    return Err("expected two joint transforms".into());
                };
                let weights = asset
                    .unpack_skin_influence(i)
                    .ok_or("missing skin weights")?
                    .weights;
                if weights[0] > 0. && weights[1] > 0. {
                    let t = draw.weight_ramp.dot(local.extend(1.)).clamp(0., 1.);
                    let grad = draw.weight_ramp.truncate() * (6. * t * (1. - t));
                    let delta = child.transform_point3(local) - parent.transform_point3(local);
                    u += delta * grad.dot(tangent) * radius;
                    v += delta * grad.dot(normal.cross(tangent)) * radius;
                }
            }
            if !center.is_finite() || !u.is_finite() || !v.is_finite() {
                return Err("nonfinite particle pose".into());
            }
            if u.cross(v).length_squared() == 0. {
                continue;
            }

            let radius = Vec3::new(u.x.hypot(v.x), u.y.hypot(v.y), u.z.hypot(v.z));
            let bounds = Bounds {
                min: center - radius,
                max: center + radius,
            };
            cloud.bounds.include(bounds);
            cloud
                .patches
                .entry(address.patch)
                .or_default()
                .include(bounds);
            cloud.samples.push(Sample {
                index: i as u32,
                center,
                u,
                v,
                rgb: point.rgb,
            });
        }
        self.work.draws_posed.set(self.work.draws_posed.get() + 1);
        self.work
            .particles_posed
            .set(self.work.particles_posed.get() + n as u64);
        let cloud = Rc::new(cloud);
        let retained = self.geometry.retained.get() + n;
        if retained <= VoxletLimits::default().max_surfel_points_per_frame {
            self.geometry
                .draws
                .borrow_mut()
                .insert(index, Rc::clone(&cloud));
            self.geometry.retained.set(retained);
        }
        Ok(cloud)
    }

    fn selections<'frame>(
        &'frame self,
        filter: Option<&Subject>,
        mut visit: impl FnMut(Selection<'frame, '_>),
    ) -> Result<(), String> {
        if filter.is_some_and(|s| s.patch.is_some() && s.part.is_none()) {
            return Err("select a part before its patch".into());
        }
        let mut found = false;
        for pose in &self.observed.actors {
            if filter.is_some_and(|s| s.actor != pose.actor_id) {
                continue;
            }
            let SourceMap::Surface { parts } = self.map(&pose.actor_id)? else {
                continue;
            };
            for index in pose.surfels.clone() {
                let draw = self
                    .observed
                    .frame
                    .surfel_instances
                    .get(index)
                    .ok_or("invalid particle range")?;
                let asset = self
                    .scene
                    .world()
                    .surfels
                    .get(draw.surfel_index as usize)
                    .ok_or("missing particle asset")?;
                let (part, map) = if let Some(id) = filter.and_then(|s| s.part.as_ref()) {
                    let Some((part, map)) = parts.get_key_value(id) else {
                        continue;
                    };
                    if map.surfel_id.as_ref() != Some(&asset.id) {
                        continue;
                    }
                    (part, map)
                } else {
                    parts
                        .iter()
                        .find(|(_, m)| m.surfel_id.as_ref() == Some(&asset.id))
                        .ok_or("missing part attribution")?
                };
                let cloud = self.cloud(index, pose, asset, map)?;
                if cloud.samples.is_empty() {
                    continue;
                }
                let (patch, bounds) = if let Some(name) = filter.and_then(|s| s.patch.as_ref()) {
                    let Some(id) = map.patches.iter().position(|p| p == name).map(|i| i as u32)
                    else {
                        continue;
                    };
                    let Some(bounds) = cloud.patches.get(&id) else {
                        continue;
                    };
                    (Some(id), *bounds)
                } else {
                    (None, cloud.bounds)
                };
                found = true;
                visit(Selection {
                    actor: &pose.actor_id,
                    part,
                    map,
                    double_sided: asset.double_sided,
                    cloud: &cloud,
                    patch,
                    bounds,
                });
            }
        }
        if !found {
            return Err("no evaluated 3D samples for this selection".into());
        }
        Ok(())
    }

    /// Visit posed centers without copying the cloud. Each index is local to the
    /// selected part's source map, never an identifier for later edits.
    pub(crate) fn visit_centers(
        &self,
        subject: &Subject,
        mut visit: impl FnMut(u32, Vec3),
    ) -> Result<(), String> {
        if subject.part.is_none() {
            return Err("select a part before querying posed centers".into());
        }
        self.selections(Some(subject), |selection| {
            for point in selection.samples() {
                visit(point.index, point.center);
            }
        })
    }

    pub(super) fn span(&self, subject: &Subject, axis: Vec3) -> Result<[f32; 2], String> {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        self.selections(Some(subject), |selection| {
            for d in selection.samples() {
                let center = d.center.dot(axis);
                let radius = axis.dot(d.u).hypot(axis.dot(d.v));
                lo = lo.min(center - radius);
                hi = hi.max(center + radius);
            }
        })?;
        Ok([lo, hi])
    }

    fn bounds(&self, subject: &Subject) -> Result<(Vec3, Vec3), String> {
        let mut bounds = Bounds::default();
        self.selections(Some(subject), |s| bounds.include(s.bounds))?;
        Ok((bounds.min, bounds.max))
    }

    /// Box separation proves a lower bound. Overlapping boxes alone cannot
    /// distinguish interpenetration from a part inside a hollow opening.
    pub(super) fn separation(&self, first: &Subject, second: &Subject) -> Result<Vec3, String> {
        let (a, b) = self.bounds(first)?;
        let (c, d) = self.bounds(second)?;
        Ok((a - d).max(c - b).max(Vec3::ZERO))
    }

    /// Keep original draw and point order for equally distant intersections.
    pub(super) fn ray(
        &self,
        subject: Option<&Subject>,
        origin: Vec3,
        dir: Vec3,
        support: bool,
    ) -> Result<Option<Hit>, String> {
        let mut best = f32::INFINITY;
        let mut hit = None;
        let mut tested = 0;
        self.selections(subject, |s| {
            if !s.bounds.intersects(origin, dir, support) {
                self.work
                    .bounds_rejections
                    .set(self.work.bounds_rejections.get() + 1);
                return;
            }
            for d in s.samples() {
                tested += 1;
                let cross = d.u.cross(d.v);
                let normal = cross.normalize();
                let facing = dir.dot(normal);
                if facing.abs() < 1e-6 || ((support || !s.double_sided) && facing > 0.) {
                    continue;
                }
                let distance = (d.center - origin).dot(normal) / facing;
                if (!support && distance < 0.) || distance.abs() >= best {
                    continue;
                }
                let p = origin + dir * distance;
                let q = p - d.center;
                if q.cross(d.v).dot(cross).hypot(d.u.cross(q).dot(cross)) > cross.length_squared() {
                    continue;
                }
                let address = &s.map.points[d.index as usize];
                best = distance.abs();
                hit = Some(Hit {
                    position: p.to_array(),
                    distance,
                    normal: normal.to_array(),
                    actor: s.actor.into(),
                    part: s.part.into(),
                    patch: s.map.patches[address.patch as usize].clone(),
                    point_id: s.map.point_id(address).map(str::to_owned),
                    section: address.section,
                    uv: address.uv,
                    rgb: d.rgb,
                });
            }
        })?;
        self.work
            .ray_disc_tests
            .set(self.work.ray_disc_tests.get() + tested);
        Ok(hit)
    }
}
