//! Axial fits. The profile gives a nominal dimension, decoded centers bound
//! quantization error, and axial rays test the actual finite-radius particle discs.
use crate::entity::Product;
use crate::pipelines::surface::{
    probes::{disc_hit, Detail, Target},
    Patch, Shape, SurfaceModel,
};
use glam::Vec3;
use serde::Serialize;
use std::collections::BTreeMap;
use std::f32::consts::TAU;

#[derive(Debug, Serialize)]
pub struct Fit {
    pub bore_radius: f32,
    pub shaft_radius: f32,
    pub axial_overlap: f32,
    pub eccentricity: f32,
    pub offset: [f32; 3],
    pub design_gap: f32,
    pub sampled_gap: Option<f32>,
    pub tested_rays: usize,
    pub blocked_rays: usize,
    pub blockers: BTreeMap<String, usize>,
}

impl Fit {
    /// Shortest translation of the shaft that satisfies the requested margin.
    pub fn correction(&self, margin: f32) -> Result<[f32; 3], String> {
        if !margin.is_finite() || margin < 0. || self.bore_radius - self.shaft_radius < margin {
            return Err("centering cannot achieve the requested clearance".into());
        }
        let amount = (margin - self.design_gap).max(0.).min(self.eccentricity);
        Ok((-Vec3::from(self.offset).normalize_or_zero() * amount).to_array())
    }
}

struct Bore {
    radius: f32,
    base: f32,
    end: f32,
    wall: usize,
}

fn bore(patch: &Patch) -> Result<Bore, String> {
    let profile = patch.profile()?;
    if profile.len() != 5 || profile.first() != profile.last() {
        return Err("fit needs an explicitly closed cylindrical bore profile".into());
    }
    let mut radii = profile.iter().map(|p| p[0]).collect::<Vec<_>>();
    let mut axial = profile.iter().map(|p| p[1]).collect::<Vec<_>>();
    for coords in [&mut radii, &mut axial] {
        coords.sort_by(f32::total_cmp);
        coords.dedup();
    }
    if radii.len() != 2
        || axial.len() != 2
        || radii[0] <= 0.
        || profile
            .windows(2)
            .any(|w| w[0][0] != w[1][0] && w[0][1] != w[1][1])
    {
        return Err("profile is not a cylindrical ring".into());
    }
    let wall = profile
        .windows(2)
        .position(|w| w[0] == [radii[0], axial[1]] && w[1] == [radii[0], axial[0]])
        .ok_or("missing inward-facing bore")?;
    if !profile
        .windows(2)
        .any(|w| w[0] == [radii[1], axial[0]] && w[1] == [radii[1], axial[1]])
    {
        return Err("missing exterior wall".into());
    }
    Ok(Bore {
        radius: radii[0],
        base: axial[0],
        end: axial[1],
        wall,
    })
}

impl SurfaceModel {
    pub fn patch(&self, target: &Target) -> Result<&Patch, String> {
        self.nodes
            .get(&target.part)
            .and_then(|n| n.patches.get(&target.patch))
            .ok_or_else(|| format!("unknown patch {}/{}", target.part, target.patch))
    }

    pub fn fit(
        &self,
        product: &Product,
        ring: &Target,
        shaft: &Target,
        detail: Detail,
    ) -> Result<Fit, String> {
        let shell = self.patch(ring)?;
        let axle = self.patch(shaft)?;
        let b = bore(shell)?;
        let Shape::Cylinder { radius, height } = axle.shape else {
            return Err("expected a cylindrical shaft".into());
        };
        let parts = product.surface_parts()?;
        let center = |t: &Target, p: &Patch| -> Result<Vec3, String> {
            Ok(
                Vec3::from(parts.get(&t.part).ok_or("missing part")?.rest_origin)
                    + Vec3::from(p.center),
            )
        };
        let origin = center(ring, shell)?;
        let axis = shell.rotation() * Vec3::Z;
        if axis.cross(axle.rotation() * Vec3::Z).length() > 1e-5 {
            return Err("skew axes need sampled distance checks".into());
        }
        let delta = center(shaft, axle)? - origin;
        let axial = delta.dot(axis);
        let overlap = (axial + height * 0.5).min(b.end) - (axial - height * 0.5).max(b.base);
        if overlap <= 0. {
            return Err("shaft and bore have no axial overlap".into());
        }
        let offset = delta - axis * axial;
        let eccentricity = offset.length();
        let gap = b.radius - radius - eccentricity;
        let mut result = Fit {
            bore_radius: b.radius,
            shaft_radius: radius,
            axial_overlap: overlap,
            eccentricity,
            offset: offset.to_array(),
            design_gap: gap,
            sampled_gap: None,
            tested_rays: 0,
            blocked_rays: 0,
            blockers: BTreeMap::new(),
        };
        let mut inner = f32::INFINITY;
        let mut outer = f32::NEG_INFINITY;
        let mut rays = Vec::new();
        if gap > 0. {
            let x = offset
                .try_normalize()
                .unwrap_or_else(|| axis.any_orthonormal_vector());
            let y = axis.cross(x);
            for i in 0..48 {
                let (sin, cos) = (TAU * i as f32 / 48.).sin_cos();
                let d = x * cos + y * sin;
                // Intersect the bore from the eccentric shaft, then bisect the open interval.
                let dot = offset.dot(d);
                let exit =
                    (b.radius * b.radius - eccentricity * eccentricity + dot * dot).sqrt() - dot;
                rays.push(origin + axis * b.base + offset + d * (radius + exit) * 0.5);
            }
        }
        result.tested_rays = rays.len();
        let mut blocked = vec![false; rays.len()];
        for view in product.views(detail)? {
            for (a, p) in view.samples() {
                let patch = &view.map.patches[a.patch as usize];
                let pos = Vec3::from(p.pos) - origin;
                let z = pos.dot(axis);
                if z < b.base - p.radius || z > b.end + p.radius {
                    continue;
                }
                let distance = (pos - axis * z).length();
                if view.part == ring.part && *patch == ring.patch && a.section as usize == b.wall {
                    inner = inner.min(distance);
                }
                if view.part == shaft.part && *patch == shaft.patch && a.section == 1 {
                    outer = outer.max(distance);
                }
                if distance > b.radius + p.radius || distance + p.radius < radius - eccentricity {
                    continue;
                }
                for (ray, flag) in rays.iter().zip(&mut blocked) {
                    if !*flag && disc_hit(*ray, axis, &p, true).is_some_and(|t| t <= b.end - b.base)
                    {
                        *flag = true;
                        result.blocked_rays += 1;
                        *result
                            .blockers
                            .entry(format!("{}/{}", view.part, patch))
                            .or_default() += 1;
                    }
                }
            }
        }
        let sampled = inner - outer;
        if sampled.is_finite() {
            result.sampled_gap = Some(sampled);
        }
        Ok(result)
    }
}
