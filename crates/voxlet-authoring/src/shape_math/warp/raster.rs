//! Local inverse mapping. Pixels are centered at (x + 0.5, y + 0.5).
mod coverage;
mod footprint;
#[cfg(test)]
mod tests;

use super::{geometry, point, Output, Request};
use glam::DVec2;
use std::{mem::size_of, sync::LazyLock};
use voxlet_compiler::media::composite_linear;
use voxlet_format::{
    media::{BlendMode, ColorSpaceTag},
    LayerSampling, VoxletLimits,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Rect {
    pub origin: [u16; 2],
    pub size: [u32; 2],
}

impl Rect {
    fn contains(self, x: u32, y: u32) -> bool {
        x.wrapping_sub(u32::from(self.origin[0])) < self.size[0]
            && y.wrapping_sub(u32::from(self.origin[1])) < self.size[1]
    }

    fn index(self, x: u32, y: u32) -> usize {
        (y - u32::from(self.origin[1])) as usize * self.size[0] as usize
            + (x - u32::from(self.origin[0])) as usize
    }

    fn include(&mut self, lo: [u16; 2], hi: [u32; 2]) {
        for axis in 0..2 {
            let end = hi[axis].max(u32::from(self.origin[axis]) + self.size[axis]);
            self.origin[axis] = self.origin[axis].min(lo[axis]);
            self.size[axis] = end - u32::from(self.origin[axis]);
        }
    }
}

struct Domain {
    bounds: Rect,
    labels: Vec<u16>,
}

// Decode each possible byte once with the sprite compiler's transfer function.
// Use opaque input here because Ink accounts for alpha and coverage together.
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        composite_linear(
            [0.; 4],
            [i as u8, 0, 0, 255],
            ColorSpaceTag::Srgb,
            1.,
            BlendMode::Over,
        )[0]
    })
});

// Match the live-layer resolve in shaders/layers.wgsl and shaders/srgb.wgsl.
fn srgb_byte(linear: f64) -> u8 {
    let c = linear.clamp(0., 1.);
    let encoded = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1. / 2.4) - 0.055
    };
    (encoded * 255.).round() as u8
}

/// Accumulate disjoint areas in premultiplied linear light, including the portion of
/// an original texel that stays in place. Quantize only the final result.
#[derive(Default)]
pub(in crate::shape_math) struct Ink {
    rgb: [f64; 3],
    alpha: f64,
}

impl Ink {
    fn scale(&mut self, factor: f64) {
        self.rgb = self.rgb.map(|c| c * factor);
        self.alpha *= factor;
    }
    fn combine(&mut self, part: Ink) {
        for (to, from) in self.rgb.iter_mut().zip(part.rgb) {
            *to += from;
        }
        self.alpha += part.alpha;
    }
    pub(in crate::shape_math) fn add(&mut self, px: [u8; 4], weight: f64) {
        let a = weight * f64::from(px[3]);
        if a == 0. {
            return;
        }
        let linear = &*LINEAR;
        for (channel, value) in self.rgb.iter_mut().zip(px) {
            *channel += a * f64::from(linear[usize::from(value)]);
        }
        self.alpha += a;
    }

    pub(in crate::shape_math) fn rgba(self) -> [u8; 4] {
        if self.alpha == 0. {
            return [0; 4];
        }
        let [r, g, b] = self.rgb.map(|c| srgb_byte(c / self.alpha));
        [r, g, b, self.alpha.round() as u8]
    }
}

pub(super) struct Image {
    pub bounds: Rect,
    pub bytes: Vec<u8>,
}

impl Image {
    /// Keep untouched pixels and the original transparent margins. Expand only
    /// for occupied samples that actually land beyond the old bounds.
    fn crop(self, to: Rect) -> Image {
        if self.bounds == to {
            return self;
        }
        let mut bytes = Vec::with_capacity(to.size[0] as usize * to.size[1] as usize * 4);
        for row in 0..to.size[1] {
            let i = self
                .bounds
                .index(to.origin[0].into(), u32::from(to.origin[1]) + row)
                * 4;
            bytes.extend_from_slice(&self.bytes[i..i + to.size[0] as usize * 4]);
        }
        Image { bounds: to, bytes }
    }

    fn texel(&self, x: u32, y: u32) -> [u8; 4] {
        if !self.bounds.contains(x, y) {
            return [0; 4];
        }
        let i = self.bounds.index(x, y);
        std::array::from_fn(|k| self.bytes[4 * i + k])
    }

    fn read(&self, domain: &Domain, label: u16, x: i32, y: i32) -> Option<[u8; 4]> {
        let (x, y) = (x as u32, y as u32);
        // A cropped-away transparent texel inside the selected component
        // still contributes to filter support. A different component never does.
        (domain.bounds.contains(x, y) && domain.labels[domain.bounds.index(x, y)] == label)
            .then(|| self.texel(x, y))
    }

    fn linear(&self, domain: &Domain, label: u16, at: DVec2, area: Option<f64>) -> Ink {
        let q = at - DVec2::splat(0.5);
        let x = q.x.floor() as i32;
        let y = q.y.floor() as i32;
        let u = q.x - x as f64;
        let v = q.y - y as f64;
        let mut ink = Ink::default();
        let mut support = 0.;
        for (dx, dy, w) in [
            (0, 0, (1. - u) * (1. - v)),
            (1, 0, u * (1. - v)),
            (0, 1, (1. - u) * v),
            (1, 1, u * v),
        ] {
            let Some(px) = self.read(domain, label, x + dx, y + dy) else {
                continue;
            };
            support += w;
            ink.add(px, w);
        }
        if let Some(area) = area.filter(|_| support > 0.) {
            // Geometry already accounts for the partial pixel. Do not attenuate
            // its alpha a second time by sampling across the component boundary.
            ink.scale(area / support);
        }
        ink
    }

    /// Translate the selected source texels themselves. This preserves their
    /// full original support even for fractional source mesh boundaries.
    fn translate(
        &self,
        domain: &Domain,
        shifts: &[Option<DVec2>],
        budget: &mut usize,
        mut write: impl FnMut(u16, u32, u32, [u8; 4]) -> Result<(), String>,
    ) -> Result<(), String> {
        if shifts.iter().all(Option::is_none) {
            return Ok(());
        }
        let mut seen = vec![0u16; domain.labels.len()];
        for (i, px) in self.bytes.as_chunks::<4>().0.iter().enumerate() {
            if px[3] == 0 {
                continue;
            }
            let x = u32::from(self.bounds.origin[0]) + i as u32 % self.bounds.size[0];
            let y = u32::from(self.bounds.origin[1]) + i as u32 / self.bounds.size[0];
            let owner = domain.labels[domain.bounds.index(x, y)];
            let Some(delta) = shifts[owner as usize] else {
                continue;
            };
            let to = DVec2::new(x as f64, y as f64) + delta;
            for row in to.y.floor() as i32..=to.y.ceil() as i32 {
                for col in to.x.floor() as i32..=to.x.ceil() as i32 {
                    charge(budget, 1)?;
                    let (x, y) = (col as u32, row as u32);
                    if !domain.bounds.contains(x, y) {
                        return Err(
                            "warp translated texel extends beyond the original canvas".into()
                        );
                    }
                    let index = domain.bounds.index(x, y);
                    if seen[index] == owner {
                        continue;
                    }
                    let from = DVec2::new(col as f64 + 0.5, row as f64 + 0.5) - delta;
                    let px = self.linear(domain, owner, from, None).rgba();
                    if px[3] != 0 {
                        write(owner, x, y, px)?;
                        seen[index] = owner;
                    }
                }
            }
        }
        Ok(())
    }
}

fn charge(budget: &mut usize, work: usize) -> Result<(), String> {
    *budget = budget
        .checked_sub(work)
        .ok_or("warp raster work exceeds budget, use smaller local patches")?;
    Ok(())
}

fn visit(
    positions: &[[f32; 2]],
    triangles: &[[usize; 3]],
    budget: &mut usize,
    mut pixel: impl FnMut(usize, u32, u32, [f64; 3]) -> Result<(), String>,
) -> Result<(), String> {
    for (i, t) in triangles.iter().enumerate() {
        let tri = t.map(|v| point(positions[v]));
        let [a, b, c] = tri;
        let lo = a.min(b).min(c).floor();
        let hi = a.max(b).max(c).ceil();
        let columns = hi.x as usize - lo.x as usize;
        let rows = hi.y as usize - lo.y as usize;
        charge(budget, columns * rows)?;
        for y in lo.y as u32..hi.y as u32 {
            for x in lo.x as u32..hi.x as u32 {
                let p = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                if let Some(w) = geometry::weights(tri, p) {
                    pixel(i, x, y, w)?;
                }
            }
        }
    }
    Ok(())
}

// A candidate must reproduce every returned vertex at the actual f32 precision.
// Comparing differences directly would miss a 0.1 px move of points at 0 and 1.
fn translations(input: &Request, result: &Output) -> Vec<Option<DVec2>> {
    let mut first = vec![usize::MAX; result.component_fits.len() + 1];
    let mut shifts = vec![None; first.len()];
    for handle in &input.handles {
        let label = result.components[handle.vertex] + 1;
        if handle.vertex < first[label] {
            first[label] = handle.vertex;
            shifts[label] = Some(point(handle.target) - point(input.positions[handle.vertex]));
        }
    }
    for (i, &component) in result.components.iter().enumerate() {
        let label = component + 1;
        if shifts[label].is_some_and(|d| {
            (point(input.positions[i]) + d).as_vec2().to_array() != result.positions[i]
        }) {
            shifts[label] = None;
        }
    }
    shifts
}

pub(super) fn warp(
    input: &Request,
    result: &Output,
    original: &Image,
    sampling: LayerSampling,
    canvas: [u32; 2],
) -> Result<Image, String> {
    let old = original.bounds;
    let mut bounds = old;
    for &p in input.positions.iter().chain(&result.positions) {
        bounds.include(p.map(|c| c.floor() as u16), p.map(|c| c.ceil() as u32));
    }
    let shifts = translations(input, result);
    if sampling == LayerSampling::Linear {
        for (i, &p) in input.positions.iter().enumerate() {
            if let Some(delta) = shifts[result.components[i] + 1] {
                // A selected texel center can lie exactly on a boundary. Its
                // translated footprint reaches half a pixel past that edge.
                if delta != delta.round() {
                    let p = (point(p) + delta).to_array();
                    bounds.include(
                        p.map(|v| (v - 0.5).floor() as u16),
                        std::array::from_fn(|j| ((p[j] + 0.5).ceil() as u32).min(canvas[j])),
                    );
                }
            }
        }
    }
    let pixels = bounds.size[0] as usize * bounds.size[1] as usize;
    let limit = VoxletLimits::default().max_uncompressed_bytes;
    // Reserve space for decoded, warped and cropped color, masks, PNG and inline output.
    let counts = if sampling == LayerSampling::Linear {
        coverage::face_counts(input, result, &shifts)
    } else {
        Vec::new()
    };
    let scratch = coverage::scratch_bytes(&counts)
        + shifts.len() * (size_of::<Option<DVec2>>() + size_of::<(bool, bool)>());
    if pixels > limit.saturating_sub(scratch) / 32 {
        return Err("warp raster workspace exceeds byte budget".into());
    }
    let mut budget = limit / 4;
    let mut domain = Domain {
        bounds,
        labels: vec![0u16; pixels],
    };
    let label = |i: usize| 1 + result.components[input.triangles[i][0]] as u16;
    visit(
        &input.positions,
        &input.triangles,
        &mut budget,
        |i, x, y, _| {
            domain.labels[bounds.index(x, y)] = label(i);
            Ok(())
        },
    )?;
    let mut rendered = Image {
        bounds,
        bytes: vec![0; pixels * 4],
    };
    let mut occupied = old;
    let mut visibility = vec![(false, false); shifts.len()];
    for (i, px) in original.bytes.as_chunks::<4>().0.iter().enumerate() {
        let x = u32::from(old.origin[0]) + i as u32 % old.size[0];
        let y = u32::from(old.origin[1]) + i as u32 / old.size[0];
        let index = bounds.index(x, y);
        let owner = domain.labels[index];
        if owner != 0 && px[3] != 0 {
            visibility[owner as usize].0 = true;
            continue;
        }
        let j = index * 4;
        rendered.bytes[j..j + 4].copy_from_slice(px);
    }
    let overlap = |x, y| {
        format!("warp overlaps unselected artwork or another component at canvas pixel ({x},{y})")
    };
    let mut write = |owner: Option<u16>, x: u32, y: u32, px: [u8; 4]| -> Result<(), String> {
        if px[3] == 0 {
            return Ok(());
        }
        let idx = bounds.index(x, y);
        if rendered.bytes[idx * 4 + 3] != 0 {
            return Err(overlap(x, y));
        }
        if let Some(owner) = owner {
            visibility[owner as usize].1 = true;
        }
        rendered.bytes[idx * 4..idx * 4 + 4].copy_from_slice(&px);
        occupied.include([x as u16, y as u16], [x + 1, y + 1]);
        Ok(())
    };
    if sampling == LayerSampling::Nearest {
        // First input face owns an exact shared edge.
        let mut seen = vec![false; pixels];
        visit(
            &result.positions,
            &input.triangles,
            &mut budget,
            |i, x, y, w| {
                let idx = bounds.index(x, y);
                if seen[idx] {
                    return Ok(());
                }
                seen[idx] = true;
                let from =
                    geometry::interpolate(input.triangles[i].map(|v| point(input.positions[v])), w);
                write(
                    Some(label(i)),
                    x,
                    y,
                    original
                        .read(
                            &domain,
                            label(i),
                            from.x.floor() as i32,
                            from.y.floor() as i32,
                        )
                        .unwrap_or([0; 4]),
                )
            },
        )?;
    } else {
        original.translate(&domain, &shifts, &mut budget, |owner, x, y, px| {
            write(Some(owner), x, y, px)
        })?;
        coverage::visit(
            input,
            result,
            original,
            &domain,
            &counts,
            &mut budget,
            |owner, x, y, area| {
                let selected = domain.labels[bounds.index(x, y)] == owner;
                // A stationary or receding sliver has no claim on a texel
                // whose center was never selected by this component.
                if !selected && area.contained {
                    return Ok(());
                }
                let mut ink = if let Some(filtered) = area.filtered {
                    filtered
                } else if area.target > 0. {
                    let from = area
                        .from
                        .ok_or("warp cannot resolve a subpixel triangle fragment")?;
                    original.linear(&domain, owner, from, Some(area.target))
                } else {
                    Ink::default()
                };
                let contributor = (ink.alpha > 0.).then_some(owner);
                if selected && area.source < 1. {
                    let before = original.texel(x, y);
                    if before[3] != 0 && contributor.is_some() && !area.contained {
                        return Err(overlap(x, y));
                    }
                    // This complement was outside the source patch. It must
                    // survive even when the target has left the pixel entirely.
                    ink.add(before, 1. - area.source);
                }
                write(contributor, x, y, ink.rgba())
            },
        )?;
    }
    if let Some((i, _)) = visibility.iter().enumerate().find(|(_, v)| v.0 && !v.1) {
        return Err(format!(
            "warp removes every visible pixel from component {}",
            i - 1
        ));
    }
    Ok(rendered.crop(occupied))
}
