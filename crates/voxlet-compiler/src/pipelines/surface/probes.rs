//! Measurements on the decoded, finite-radius discs. All coordinates are in model
//! rest space. Rendering, occlusion at a pixel and continuous solidity are separate questions.
use super::{finite, unit, Address, PartMap, Shape, SurfaceModel};
use crate::entity::{Product, SourceMap};
use crate::pipelines::mesh::FlatSpatialGrid;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxlet_format::{SurfelAsset, UnpackedSurfel, VoxletLimits};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    Coarse,
    #[default]
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub part: String,
    pub patch: String,
}

#[derive(Debug, Serialize)]
pub struct Hit {
    pub part: String,
    pub patch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_id: Option<String>,
    pub section: u32,
    pub uv: [f32; 2],
    pub distance: f32,
    pub position: [f32; 3],
    pub sample: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub rgb: [u8; 3],
}

#[derive(Debug, Serialize)]
pub struct Coverage {
    pub probes: usize,
    pub missed: usize,
    pub fraction: f32,
    pub first_miss: Option<[f32; 3]>,
}

pub(crate) struct SurfaceView<'a> {
    pub part: &'a str,
    pub map: &'a PartMap,
    asset: &'a SurfelAsset,
    count: usize,
    gain: f32,
}

impl SurfaceView<'_> {
    pub(crate) fn samples(&self) -> impl Iterator<Item = (&Address, UnpackedSurfel)> + '_ {
        self.map
            .points
            .iter()
            .zip(&self.asset.points)
            .take(self.count)
            .map(|(a, &w)| {
                let mut p = self.asset.unpack_point(w);
                p.radius *= self.gain;
                p.pos = (Vec3::from(p.pos) + Vec3::from(self.map.rest_origin)).to_array();
                (a, p)
            })
    }
}

pub(crate) fn disc_hit(
    origin: Vec3,
    dir: Vec3,
    p: &UnpackedSurfel,
    two_sided: bool,
) -> Option<f32> {
    let n = Vec3::from(p.normal);
    let denom = n.dot(dir);
    if denom.abs() < 1e-6 || (!two_sided && denom > 0.) {
        return None;
    }
    let diff = Vec3::from(p.pos) - origin;
    let distance = diff.dot(n) / denom;
    (distance >= 0. && (diff - dir * distance).length_squared() <= p.radius * p.radius)
        .then_some(distance)
}

impl Product {
    pub(crate) fn surface_parts(&self) -> Result<&BTreeMap<String, PartMap>, String> {
        let SourceMap::Surface { parts } = &self.locations else {
            return Err("expected particle surface".into());
        };
        Ok(parts)
    }

    pub(crate) fn views(&self, detail: Detail) -> Result<Vec<SurfaceView<'_>>, String> {
        let mut views = Vec::new();
        for (part, map) in self.surface_parts()? {
            let Some(id) = &map.surfel_id else { continue };
            let asset = self
                .bundle
                .surfels
                .iter()
                .find(|s| s.id == *id)
                .ok_or("unbound particle asset")?;
            if map.points.len() != asset.points.len()
                || map
                    .points
                    .iter()
                    .any(|a| a.patch as usize >= map.patches.len())
            {
                return Err(format!("stale addresses for {part}"));
            }
            let level = match detail {
                Detail::Full => asset.lod_levels.last(),
                Detail::Coarse => asset.lod_levels.first(),
            };
            let (count, gain) = level.map_or((asset.points.len(), 1.), |l| {
                (l.count as usize, l.radius_multiplier)
            });
            views.push(SurfaceView {
                part,
                map,
                asset,
                count,
                gain,
            });
        }
        Ok(views)
    }

    pub fn pick(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        detail: Detail,
    ) -> Result<Option<Hit>, String> {
        let origin = finite(origin)?;
        let dir = unit(direction)?;
        let mut closest = None;
        let mut best = f32::INFINITY;
        for view in self.views(detail)? {
            for (a, p) in view.samples() {
                let Some(t) = disc_hit(origin, dir, &p, view.asset.double_sided) else {
                    continue;
                };
                if t >= best {
                    continue;
                }
                best = t;
                closest = Some(Hit {
                    part: view.part.into(),
                    patch: view.map.patches[a.patch as usize].clone(),
                    point_id: view.map.point_id(a).map(str::to_owned),
                    section: a.section,
                    uv: a.uv,
                    distance: t,
                    position: (origin + dir * t).to_array(),
                    sample: p.pos,
                    normal: p.normal,
                    tangent: Vec3::from(p.normal).any_orthonormal_vector().to_array(),
                    rgb: p.rgb,
                });
            }
        }
        Ok(closest)
    }

    /// Count discs crossing a plane. This is a sampled section, not a claim of closure.
    pub fn section(
        &self,
        origin: [f32; 3],
        normal: [f32; 3],
        detail: Detail,
    ) -> Result<BTreeMap<String, BTreeMap<String, usize>>, String> {
        let origin = finite(origin)?;
        let axis = unit(normal)?;
        let mut out = BTreeMap::<String, BTreeMap<String, usize>>::new();
        for view in self.views(detail)? {
            for (a, p) in view.samples() {
                let d = axis.dot(Vec3::from(p.pos) - origin);
                let cosine = axis.dot(Vec3::from(p.normal));
                if d * d <= p.radius * p.radius * (1. - cosine * cosine).max(0.) {
                    *out.entry(view.part.to_owned())
                        .or_default()
                        .entry(view.map.patches[a.patch as usize].clone())
                        .or_default() += 1;
                }
            }
        }
        Ok(out)
    }
}

impl SurfaceModel {
    /// Hold-out samples use two staggered grids. A nearby parallel wall cannot
    /// cover a missing point because source section and normal must agree.
    pub fn coverage(
        &self,
        product: &Product,
        target: &Target,
        detail: Detail,
    ) -> Result<Coverage, String> {
        let node = self.nodes.get(&target.part).ok_or("missing node")?;
        let patch = node.patches.get(&target.patch).ok_or("missing patch")?;
        if matches!(patch.shape, Shape::Points { .. }) {
            return Err("raw points lack an independent reference surface".into());
        }
        let mut expected = patch.clone();
        expected.strokes.clear();
        let reference = super::Node {
            patches: BTreeMap::from([(target.patch.clone(), expected)]),
            offset: [0.; 3],
            axis: None,
            binding: Default::default(),
            anchors: BTreeMap::new(),
        };
        let view = product
            .views(detail)?
            .into_iter()
            .find(|v| v.part == target.part);
        let origin = Vec3::from(
            product
                .surface_parts()?
                .get(&target.part)
                .ok_or("missing part")?
                .rest_origin,
        );
        let mut points = Vec::new();
        let mut positions = Vec::new();
        let mut cell = patch.spacing.unwrap_or(self.spacing);
        if let Some(view) = view {
            for (a, p) in view
                .samples()
                .filter(|(a, _)| view.map.patches[a.patch as usize] == target.patch)
            {
                positions.push(Vec3::from(p.pos) - origin);
                points.push((a.section, p));
                cell = cell.max(p.radius * 1.2);
            }
        }
        let grid = FlatSpatialGrid::build(&positions, cell);
        let mut probes = 0;
        let mut missed = 0;
        let mut first_miss = None;
        for phase in [[0.13, 0.81], [0.87, 0.19]] {
            let expected = reference.sample(
                self.spacing,
                phase,
                VoxletLimits::default().max_surfel_points_per_asset,
            )?;
            for (a, p) in expected.refs.iter().zip(&expected.points) {
                probes += 1;
                let pos = Vec3::from(p.pos);
                let mut found = false;
                grid.for_each_in_27(grid.cell_of(pos), |i| {
                    let (sec, q) = points[i];
                    if sec != a.section || Vec3::from(q.normal).dot(Vec3::from(p.normal)) < 0.8 {
                        return;
                    }
                    let d = positions[i] - pos;
                    let h = d.dot(Vec3::from(q.normal));
                    found |= h.abs() <= q.radius * 0.35
                        && d.length_squared() - h * h <= q.radius * q.radius;
                });
                if !found {
                    missed += 1;
                    first_miss.get_or_insert((pos + origin).to_array());
                }
            }
        }
        if probes == 0 {
            return Err("no independent coverage probes".into());
        }
        Ok(Coverage {
            probes,
            missed,
            fraction: 1. - missed as f32 / probes as f32,
            first_miss,
        })
    }
}
