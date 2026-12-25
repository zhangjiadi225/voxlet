use super::{finite, positive, unit, Address, Effect, Material, Node, Patch, Shape};
use crate::media::storage::check_id;
use glam::{Vec2, Vec3};
use std::f32::consts::{PI, TAU};
use voxlet_format::UnpackedSurfel;

#[derive(Default)]
pub(crate) struct Samples {
    pub points: Vec<UnpackedSurfel>,
    pub refs: Vec<Address>,
    pub ranks: Vec<u8>,
    pub area: f32,
}

/// Nested square and checkerboard grids. Keeping end rows/columns prevents
/// dropping a narrow rim or opening seams where the number of cells is even.
fn grid_rank(x: usize, y: usize, cols: usize, rows: usize) -> u8 {
    let trailing = |i: usize, n: usize| {
        if i + 1 == n {
            usize::BITS
        } else {
            i.trailing_zeros()
        }
    };
    let (a, b) = (trailing(x, cols), trailing(y, rows));
    (2 * a.min(b) + u32::from(a == b)) as u8
}

impl Node {
    pub(crate) fn sample(
        &self,
        spacing: f32,
        phase: [f32; 2],
        limit: usize,
    ) -> Result<Samples, String> {
        positive(spacing)?;
        let mut samples = Samples::default();
        let mut remaining = limit;
        for (index, (id, patch)) in self.patches.iter().enumerate() {
            check_id(id).map_err(|e| e.to_string())?;
            patch.material.validate()?;
            patch.validate_strokes()?;
            let spacing = positive(patch.spacing.unwrap_or(spacing))?;
            let mut affected = vec![false; patch.strokes.len()];
            finite(patch.rotation_deg)?;
            let rotation = patch.rotation();
            let center = finite(patch.center)?;
            let mut reserve = |count: usize| -> Result<(), String> {
                remaining = remaining
                    .checked_sub(count)
                    .ok_or_else(|| format!("{id}: surface exceeds point budget"))?;
                Ok(())
            };
            let mut put = |section: usize,
                           uv: [f32; 2],
                           pos: Vec3,
                           normal: Vec3,
                           radius: f32,
                           mut m: Material,
                           point: Option<&str>,
                           rank: u8| {
                let mut visible = true;
                for (i, stroke) in patch.strokes.iter().enumerate() {
                    if stroke.region.contains(section as u32, uv, point) {
                        affected[i] = true;
                        match stroke.effect {
                            Effect::Paint { material } => m = material,
                            Effect::Erase => visible = false,
                            Effect::Restore => visible = true,
                        }
                    }
                }
                if !visible {
                    return;
                }
                samples.points.push(UnpackedSurfel {
                    pos: (center + rotation * pos).to_array(),
                    normal: (rotation * normal).to_array(),
                    radius,
                    rgb: m.rgb,
                    metallic: m.metallic,
                    roughness: m.roughness,
                    emissive: m.emissive,
                });
                samples.ranks.push(rank);
                samples.refs.push(Address {
                    patch: index as u32,
                    section: section as u32,
                    uv,
                });
            };
            let count = |span: f32| (span / spacing).ceil().max(1.) as usize;
            match &patch.shape {
                Shape::Points { points } => {
                    reserve(points.len())?;
                    for (section, (name, p)) in points.iter().enumerate() {
                        check_id(name).map_err(|e| e.to_string())?;
                        let mat = p.material.unwrap_or(patch.material);
                        mat.validate()?;
                        put(
                            section,
                            [0., 0.],
                            finite(p.pos)?,
                            unit(p.normal)?,
                            positive(p.radius)?,
                            mat,
                            Some(name),
                            u8::MAX,
                        );
                        samples.area += PI * p.radius * p.radius;
                    }
                }
                Shape::Plane { .. } | Shape::Box { .. } => {
                    for (section, (origin, u, v)) in patch.planes()?.into_iter().enumerate() {
                        let normal = u.cross(v).try_normalize().ok_or("degenerate plane")?;
                        let (cols, rows) = (count(u.length()), count(v.length()));
                        reserve(cols.saturating_mul(rows))?;
                        let radius =
                            0.79 * (u.length() / cols as f32).max(v.length() / rows as f32);
                        samples.area += u.cross(v).length();
                        for y in 0..rows {
                            let t = (y as f32 + phase[1]) / rows as f32;
                            for x in 0..cols {
                                let s = (x as f32 + phase[0]) / cols as f32;
                                put(
                                    section,
                                    [s, t],
                                    origin + u * (s - 0.5) + v * (t - 0.5),
                                    normal,
                                    radius,
                                    patch.material,
                                    None,
                                    grid_rank(x, y, cols, rows),
                                );
                            }
                        }
                    }
                }
                Shape::Cylinder { .. } | Shape::Revolve { .. } => {
                    let profile = patch.profile()?;
                    for (section, seg) in profile.windows(2).enumerate() {
                        let a = Vec2::from(seg[0]);
                        let delta = Vec2::from(seg[1]) - a;
                        let len = positive(delta.length())?;
                        let rows = count(len);
                        let step = len / rows as f32;
                        // Even the innermost ring consumes samples. Check before entering the loop.
                        reserve(rows.saturating_mul(6))?;
                        for j in 0..rows {
                            let t = (j as f32 + phase[1]) / rows as f32;
                            let rz = a + delta * t;
                            let perimeter = TAU * rz.x;
                            let cols = count(perimeter).max(6);
                            reserve(cols - 6)?;
                            let radius = 0.82 * step.max(perimeter / cols as f32);
                            samples.area += perimeter * step;
                            for i in 0..cols {
                                let s = (i as f32 + phase[0]) / cols as f32;
                                let (sin, cos) = (s * TAU).sin_cos();
                                let radial = Vec3::new(cos, sin, 0.);
                                let normal = (radial * delta.y - Vec3::Z * delta.x) / len;
                                put(
                                    section,
                                    [s, t],
                                    radial * rz.x + Vec3::Z * rz.y,
                                    normal,
                                    radius,
                                    patch.material,
                                    None,
                                    grid_rank(i, j, cols, rows),
                                );
                            }
                        }
                    }
                }
            }
            if let Some(i) = affected.iter().position(|hit| !*hit) {
                return Err(format!(
                    "{}: no samples in stroke {}, increase local density or reselect",
                    id, patch.strokes[i].id
                ));
            }
        }
        if !samples.area.is_finite()
            || samples.points.iter().any(|p| {
                !Vec3::from(p.pos).is_finite()
                    || !Vec3::from(p.normal).is_finite()
                    || !p.radius.is_finite()
                    || p.radius <= 0.
            })
        {
            return Err("non-finite or degenerate surface sample".into());
        }
        Ok(samples)
    }
}

impl Patch {
    fn planes(&self) -> Result<Vec<(Vec3, Vec3, Vec3)>, String> {
        match self.shape {
            Shape::Plane { size: [x, y] } => Ok(vec![(
                Vec3::ZERO,
                Vec3::X * positive(x)?,
                Vec3::Y * positive(y)?,
            )]),
            Shape::Box { size: [x, y, z] } => {
                let (x, y, z) = (
                    Vec3::X * positive(x)?,
                    Vec3::Y * positive(y)?,
                    Vec3::Z * positive(z)?,
                );
                Ok(vec![
                    (x * 0.5, y, z),
                    (-x * 0.5, -y, z),
                    (y * 0.5, z, x),
                    (-y * 0.5, -z, x),
                    (z * 0.5, x, y),
                    (-z * 0.5, -x, y),
                ])
            }
            _ => Err("expected a plane or box".into()),
        }
    }

    pub fn profile(&self) -> Result<Vec<[f32; 2]>, String> {
        match &self.shape {
            Shape::Cylinder { radius, height } => {
                let r = positive(*radius)?;
                let h = positive(*height)? * 0.5;
                Ok(vec![[0., -h], [r, -h], [r, h], [0., h]])
            }
            Shape::Revolve { profile } => {
                if profile.len() < 2
                    || profile
                        .iter()
                        .any(|&[r, z]| r < 0. || !r.is_finite() || !z.is_finite())
                    || profile
                        .windows(2)
                        .any(|w| w[0] == w[1] || w[0][0] == 0. && w[1][0] == 0.)
                {
                    return Err("expected distinct [radius, z] knots with nonnegative radii".into());
                }
                Ok(profile.clone())
            }
            _ => Err("expected a surface of revolution".into()),
        }
    }
}
