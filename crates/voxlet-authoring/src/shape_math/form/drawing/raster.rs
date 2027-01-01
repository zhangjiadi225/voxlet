//! Nearest uses the exact inverse at pixel centers. Linear integrates source
//! coverage in premultiplied linear light, including subpixel sheared strips.
mod coverage;

use super::{Axis, Drawing};
use crate::shape_math::warp::Ink;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ops::Range;
use voxlet_format::{LayerSampling, VoxletLimits};

#[derive(PartialEq)]
pub(super) struct Tile {
    pub origin: [u16; 2],
    pub size: [u32; 2],
    pub bytes: Vec<u8>,
}

impl Tile {
    pub fn count(&self) -> usize {
        self.bytes
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] != 0)
            .count()
    }

    fn texel(&self, x: i32, y: i32) -> [u8; 4] {
        let x = x.wrapping_sub(i32::from(self.origin[0]));
        let y = y.wrapping_sub(i32::from(self.origin[1]));
        if x < 0 || y < 0 || x as u32 >= self.size[0] || y as u32 >= self.size[1] {
            return [0; 4];
        }
        let i = (y as usize * self.size[0] as usize + x as usize) * 4;
        std::array::from_fn(|c| self.bytes[i + c])
    }

    // Continuous coverage can land between pixel centers or quantize to zero.
    // Keep the author's original rectangle and only grow it for actual ink.
    fn trim_growth(&mut self, src: &Self) -> Range<usize> {
        if self.size == src.size {
            return 0..self.size[1] as usize;
        }
        let stride = self.size[0] as usize;
        let [mut left, mut top] =
            std::array::from_fn(|i| usize::from(src.origin[i] - self.origin[i]));
        let (mut right, mut bottom) = (left + src.size[0] as usize, top + src.size[1] as usize);
        for (y, row) in self
            .bytes
            .as_chunks::<4>()
            .0
            .chunks_exact(stride)
            .enumerate()
        {
            if let Some(first) = row.iter().position(|p| p[3] != 0) {
                let last = row.iter().rposition(|p| p[3] != 0).expect("occupied row");
                left = left.min(first);
                right = right.max(last + 1);
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
        let width = right - left;
        for y in top..bottom {
            let start = (y * stride + left) * 4;
            self.bytes
                .copy_within(start..start + width * 4, (y - top) * width * 4);
        }
        self.bytes.truncate(width * (bottom - top) * 4);
        self.origin[0] += left as u16;
        self.origin[1] += top as u16;
        self.size = [width as u32, (bottom - top) as u32];
        top..bottom
    }
}

fn valid_rect(origin: [u16; 2], size: [u32; 2]) -> bool {
    size[0] > 0
        && size[1] > 0
        && u32::from(origin[0])
            .checked_add(size[0])
            .is_some_and(|end| end <= u32::from(u16::MAX))
        && u32::from(origin[1])
            .checked_add(size[1])
            .is_some_and(|end| end <= u32::from(u16::MAX))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NearestRow {
    source_y: i32,
    scale_bits: u64,
    shift_bits: u64,
}

impl NearestRow {
    fn new(source_y: i32, scale: f64, shift: f64) -> Self {
        Self {
            source_y,
            scale_bits: scale.to_bits(),
            shift_bits: shift.to_bits(),
        }
    }

    fn valid(self) -> bool {
        let scale = f64::from_bits(self.scale_bits);
        let shift = f64::from_bits(self.shift_bits);
        scale.is_finite() && scale > 0. && shift.is_finite()
    }

    fn source_x(self, center: f64) -> i32 {
        let scale = f64::from_bits(self.scale_bits);
        let shift = f64::from_bits(self.shift_bits);
        let edge = ((center - shift) / scale).round();
        cell(edge, edge * scale + shift, center)
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Exact per-row nearest-neighbor inverse parameters for a rendered tile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NearestRows {
    old_origin: [u16; 2],
    old_size: [u32; 2],
    new_origin: [u16; 2],
    new_size: [u32; 2],
    rows: Vec<NearestRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    overrides: Vec<([u16; 2], [u16; 2])>,
    #[serde(default, skip_serializing_if = "is_false")]
    resampled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    coverage: Option<coverage::Coverage>,
}

impl NearestRows {
    fn identity_overrides(
        old_origin: [u16; 2],
        old_size: [u32; 2],
        new_origin: [u16; 2],
        new_size: [u32; 2],
        mut overrides: Vec<([u16; 2], [u16; 2])>,
        resampled: bool,
        label: &str,
    ) -> Result<Self, String> {
        if !valid_rect(old_origin, old_size) || !valid_rect(new_origin, new_size) {
            return Err(format!("invalid tile bounds for {label} trace"));
        }
        overrides.sort_unstable_by_key(|&(dst, _)| dst);
        overrides.shrink_to_fit();
        let rows = (0..new_size[1])
            .map(|j| NearestRow::new(i32::from(new_origin[1]) + j as i32, 1., 0.))
            .collect();
        let trace = Self {
            old_origin,
            old_size,
            new_origin,
            new_size,
            rows,
            overrides,
            resampled,
            coverage: None,
        };
        if !trace.valid_overrides() {
            return Err(format!("invalid {label} trace"));
        }
        Ok(trace)
    }

    /// Builds a tile lineage map with identity canvas rows and sparse local overrides
    /// for `(new_local_dest, old_local_source)` pixel moves.
    pub(crate) fn local_moves(
        old_origin: [u16; 2],
        old_size: [u32; 2],
        new_origin: [u16; 2],
        new_size: [u32; 2],
        moves: Vec<([u16; 2], [u16; 2])>,
    ) -> Result<Self, String> {
        Self::identity_overrides(
            old_origin,
            old_size,
            new_origin,
            new_size,
            moves,
            false,
            "local move",
        )
    }

    /// Builds a tile lineage map with unchanged bounds, identity rows, and sparse
    /// `(local_dest, local_source)` nearest-neighbor inverse samples.
    pub(crate) fn resampled(
        origin: [u16; 2],
        size: [u32; 2],
        overrides: Vec<([u16; 2], [u16; 2])>,
    ) -> Result<Self, String> {
        Self::identity_overrides(origin, size, origin, size, overrides, true, "resampled")
    }

    fn identity_row(&self, row: usize) -> NearestRow {
        NearestRow::new(i32::from(self.new_origin[1]) + row as i32, 1., 0.)
    }

    fn has_identity_rows(&self) -> bool {
        self.old_origin == self.new_origin
            && self.old_size == self.new_size
            && self
                .rows
                .iter()
                .enumerate()
                .all(|(j, &row)| row == self.identity_row(j))
    }

    fn has_valid_shape(&self) -> bool {
        valid_rect(self.old_origin, self.old_size)
            && valid_rect(self.new_origin, self.new_size)
            && self.rows.len() == self.new_size[1] as usize
    }

    fn valid_overrides(&self) -> bool {
        if self.overrides.is_empty() {
            return true;
        }
        let mut prev_dst: Option<[u16; 2]> = None;
        let mut seen_src = (!self.resampled).then(|| HashSet::with_capacity(self.overrides.len()));
        for &(dst, src) in &self.overrides {
            if u32::from(dst[0]) >= self.new_size[0]
                || u32::from(dst[1]) >= self.new_size[1]
                || u32::from(src[0]) >= self.old_size[0]
                || u32::from(src[1]) >= self.old_size[1]
                || prev_dst.is_some_and(|prev| prev >= dst)
                || seen_src.as_mut().is_some_and(|seen| !seen.insert(src))
            {
                return false;
            }
            prev_dst = Some(dst);
        }
        true
    }

    pub(crate) fn is_coverage(&self) -> bool {
        self.coverage.is_some()
    }

    pub(crate) fn contributors(&self, dst_local: [u16; 2]) -> impl Iterator<Item = [u16; 2]> + '_ {
        let old_size = self.old_size;
        let valid = self.rows.is_empty()
            && self.overrides.is_empty()
            && !self.resampled
            && valid_rect(self.old_origin, self.old_size)
            && valid_rect(self.new_origin, self.new_size)
            && u32::from(dst_local[0]) < self.new_size[0]
            && u32::from(dst_local[1]) < self.new_size[1];
        self.coverage
            .as_ref()
            .filter(|_| valid)
            .into_iter()
            .flat_map(move |coverage| coverage.sources(dst_local))
            .filter(move |&src| u32::from(src[0]) < old_size[0] && u32::from(src[1]) < old_size[1])
    }

    pub(crate) fn source(&self, dst_local: [u16; 2]) -> Option<[u16; 2]> {
        if self.coverage.is_some()
            || !self.has_valid_shape()
            || u32::from(dst_local[0]) >= self.new_size[0]
            || u32::from(dst_local[1]) >= self.new_size[1]
        {
            return None;
        }
        let row = *self.rows.get(usize::from(dst_local[1]))?;
        if self.resampled
            && (self.old_origin != self.new_origin
                || self.old_size != self.new_size
                || row != self.identity_row(usize::from(dst_local[1])))
        {
            return None;
        }
        if let Ok(index) = self
            .overrides
            .binary_search_by_key(&dst_local, |&(dst, _)| dst)
        {
            let src = self.overrides[index].1;
            return (u32::from(src[0]) < self.old_size[0] && u32::from(src[1]) < self.old_size[1])
                .then_some(src);
        }
        if self.resampled {
            return Some(dst_local);
        }
        if !row.valid() {
            return None;
        }
        let to_local = |v: i32, origin: u16, len: u32| -> Option<u16> {
            let local = v
                .checked_sub(i32::from(origin))
                .and_then(|d| u16::try_from(d).ok())?;
            (u32::from(local) < len).then_some(local)
        };
        let local_y = to_local(row.source_y, self.old_origin[1], self.old_size[1])?;
        let center = f64::from(self.new_origin[0]) + f64::from(dst_local[0]) + 0.5;
        let local_x = to_local(row.source_x(center), self.old_origin[0], self.old_size[0])?;
        Some([local_x, local_y])
    }

    pub(crate) fn matches(
        &self,
        old_origin: [u16; 2],
        old_size: [u32; 2],
        new_origin: [u16; 2],
        new_size: [u32; 2],
    ) -> bool {
        if self.old_origin != old_origin
            || self.old_size != old_size
            || self.new_origin != new_origin
            || self.new_size != new_size
        {
            return false;
        }
        if let Some(coverage) = &self.coverage {
            return valid_rect(self.old_origin, self.old_size)
                && valid_rect(self.new_origin, self.new_size)
                && self.rows.is_empty()
                && self.overrides.is_empty()
                && !self.resampled
                && coverage.valid(self.old_size, self.new_size);
        }
        self.has_valid_shape()
            && if self.resampled {
                self.has_identity_rows()
            } else {
                self.rows.iter().all(|row| row.valid())
            }
            && self.valid_overrides()
    }

    pub(crate) const fn rows_byte_cost(height: usize) -> usize {
        height.saturating_mul(size_of::<NearestRow>())
    }

    pub(crate) fn byte_cost(&self) -> usize {
        self.rows
            .capacity()
            .saturating_mul(size_of::<NearestRow>())
            .saturating_add(
                self.overrides
                    .capacity()
                    .saturating_mul(size_of::<([u16; 2], [u16; 2])>()),
            )
            .saturating_add(
                self.coverage
                    .as_ref()
                    .map_or(0, coverage::Coverage::byte_cost),
            )
    }
}

struct Map<'a> {
    axis: &'a Axis,
    drawing: &'a Drawing,
}

#[derive(Clone, Copy)]
struct Row {
    y: f64,
    scale: f64,
    shift: f64,
}

impl Row {
    fn x(self, x: f64) -> f64 {
        x * self.scale + self.shift
    }
}

impl Map<'_> {
    fn row(&self, y: f64) -> Result<Row, String> {
        let [cx, cy] = self.drawing.origin;
        let unit = self.drawing.unit;
        let h = (y - cy) / unit;
        let s = self.axis.slice(h)?;
        let shift = cx * (1. - s.scale.x) + unit * s.shift.x;
        let to = y + unit * (s.height - h);
        if !shift.is_finite() || !to.is_finite() || !s.scale.x.recip().is_finite() {
            return Err("form exceeds canvas working precision".into());
        }
        Ok(Row {
            y: to,
            scale: s.scale.x,
            shift,
        })
    }

    // One bracket per destination row. Keep exact fixed rows for unmodified art.
    fn inverse(&self, y: f64) -> Result<f64, String> {
        if self.row(y)?.y == y {
            return Ok(y);
        }
        let unit = self.drawing.unit;
        let cy = self.drawing.origin[1];
        let knots = &self.axis.0;
        let k = knots.partition_point(|s| s.to < (y - cy) / unit);
        if k == 0 || k == knots.len() {
            let pin = &knots[k.min(knots.len() - 1)];
            return Ok(y + (pin.at - pin.to) * unit);
        }
        let mut lo = cy + unit * knots[k - 1].at;
        let mut hi = cy + unit * knots[k].at;
        for _ in 0..52 {
            let mid = lo.midpoint(hi);
            let mapped = self.row(mid)?.y;
            if mapped == y {
                return Ok(mid);
            }
            if mapped < y {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        if !lo.is_finite() || !hi.is_finite() || hi - lo > 1e-6 {
            return Err("form inverse loses precision in pixel coordinates".into());
        }
        Ok(lo.midpoint(hi))
    }

    /// At a fixed x the scale and shift use one common monotone blend. Limits
    /// occur at row ends or intervening knots, including subpixel stations.
    fn bounds(&self, src: &Tile, canvas: [u16; 2]) -> Result<([u16; 2], [u32; 2]), String> {
        let mut lo = src.origin;
        let mut hi = [
            u32::from(lo[0]) + src.size[0],
            u32::from(lo[1]) + src.size[1],
        ];
        let mut any = false;
        let knots = &self.axis.0;
        for (j, row) in src
            .bytes
            .as_chunks::<4>()
            .0
            .chunks_exact(src.size[0] as usize)
            .enumerate()
        {
            let Some(first) = row.iter().position(|p| p[3] != 0) else {
                continue;
            };
            let last = row.iter().rposition(|p| p[3] != 0).expect("nonempty row");
            any = true;
            let x = f64::from(src.origin[0]);
            let y = f64::from(src.origin[1]) + j as f64;
            let py = |at: f64| self.drawing.origin[1] + self.drawing.unit * at;
            let k = knots.partition_point(|s| py(s.at) <= y);
            let inner = knots[k..]
                .iter()
                .map(|s| py(s.at))
                .take_while(|v| *v < y + 1.);
            for at in [y, y + 1.].into_iter().chain(inner) {
                let row = self.row(at)?;
                let (l, r) = (row.x(x + first as f64), row.x(x + last as f64 + 1.));
                if !l.is_finite()
                    || !r.is_finite()
                    || r <= l
                    || l < -1e-8
                    || row.y < -1e-8
                    || r > f64::from(canvas[0]) + 1e-8
                    || row.y > f64::from(canvas[1]) + 1e-8
                {
                    return Err(format!(
                        "form would clip occupied source row {y} at the canvas edge"
                    ));
                }
                let snap = |v: f64| {
                    if (v.round() - v).abs() < 1e-8 {
                        v.round()
                    } else {
                        v
                    }
                };
                lo[0] = lo[0].min(snap(l).floor() as u16);
                lo[1] = lo[1].min(snap(row.y).floor() as u16);
                hi[0] = hi[0].max(snap(r).ceil() as u32);
                hi[1] = hi[1].max(snap(row.y).ceil() as u32);
            }
        }
        if !any {
            return Err("form source drawing has no occupied pixels".into());
        }
        Ok((lo, [hi[0] - u32::from(lo[0]), hi[1] - u32::from(lo[1])]))
    }
}

fn overlap(a: f64, b: f64, i: i32) -> f64 {
    let v = f64::from(i);
    (b.min(v + 1.) - a.max(v)).max(0.)
}

// Texels are half-open. An inverse can miss an exact integer by a few ulps
// (e.g. bisection on a nine-row strip translated by half a pixel). Decide
// which side owns the center in destination space, without an epsilon.
fn cell(edge: f64, mapped: f64, center: f64) -> i32 {
    (if mapped > center { edge - 1. } else { edge }) as i32
}

struct Strip<'a> {
    first: i32,
    last: i32,
    texels: &'a [[u8; 4]],
}

struct Integrator<'a, 'm, 'c> {
    map: &'m Map<'a>,
    origin: i32,
    src_origin_x: i32,
    ink: Vec<Ink>,
    remaining: usize,
    coverage: Option<&'c mut coverage::Coverage>,
}

impl Integrator<'_, '_, '_> {
    fn charge(&mut self, n: usize) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(n)
            .ok_or("form raster work exceeds budget")?;
        Ok(())
    }

    // Each interval is inside one source and one destination row and
    // contains no station break. Both ends of a given strip move monotonically.
    // Subdivide on image-space drift, independent of transparent PNG padding.
    fn band(
        &mut self,
        strip: &Strip<'_>,
        src_y: u16,
        dst_y: u16,
        a: f64,
        b: f64,
        depth: u8,
    ) -> Result<(), String> {
        self.charge(1)?;
        let lo = self.map.row(a)?;
        let hi = self.map.row(b)?;
        let mid = a.midpoint(b);
        if [strip.first, strip.last].iter().any(|&x| {
            let x = f64::from(x);
            (lo.x(x) - hi.x(x)).abs() > 0.25
        }) {
            if depth >= 32 || mid == a || mid == b {
                return Err("form shear exceeds pixel precision".into());
            }
            self.band(strip, src_y, dst_y, a, mid, depth + 1)?;
            return self.band(strip, src_y, dst_y, mid, b, depth + 1);
        }
        let height = hi.y - lo.y;
        if height <= 0. {
            return Ok(());
        }
        let row = self.map.row(mid)?;
        self.charge(strip.texels.len())?;
        for (i, &color) in strip.texels.iter().enumerate() {
            if color[3] == 0 {
                continue;
            }
            let x = f64::from(strip.first) + i as f64;
            let left = row.x(x);
            let right = row.x(x + 1.);
            let range = left.floor() as i32..right.ceil() as i32;
            self.charge(range.len())?;
            for col in range {
                let weight = height * overlap(left, right, col);
                if weight > 1e-8 {
                    self.ink
                        .get_mut((col - self.origin) as usize)
                        .ok_or("form sample escaped the occupied bounds")?
                        .add(color, weight);
                    if let Some(coverage) = self.coverage.as_deref_mut() {
                        let dst_x = u16::try_from(col)
                            .map_err(|_| "form coverage destination coordinate overflow")?;
                        let src_x = strip
                            .first
                            .checked_sub(self.src_origin_x)
                            .and_then(|base| usize::try_from(base).ok())
                            .and_then(|base| base.checked_add(i))
                            .and_then(|v| u16::try_from(v).ok())
                            .ok_or("form coverage source coordinate overflow")?;
                        coverage.record([dst_x, dst_y], [src_x, src_y])?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn linear_rows(
    map: &Map<'_>,
    src: &Tile,
    output: &mut Tile,
    limit: usize,
    coverage: Option<&mut coverage::Coverage>,
) -> Result<(), String> {
    let [w, h] = output.size;
    let x = i32::from(src.origin[0]);
    let mut integrator = Integrator {
        map,
        origin: i32::from(output.origin[0]),
        src_origin_x: x,
        ink: std::iter::repeat_with(Ink::default)
            .take(w as usize)
            .collect(),
        remaining: limit / 4,
        coverage,
    };
    let origin = f64::from(src.origin[1]);
    let rows = src
        .bytes
        .as_chunks::<4>()
        .0
        .chunks_exact(src.size[0] as usize)
        .map(|line| {
            let first = line.iter().position(|p| p[3] != 0)?;
            let last = line.iter().rposition(|p| p[3] != 0)? + 1;
            Some(Strip {
                first: x + first as i32,
                last: x + last as i32,
                texels: &line[first..last],
            })
        })
        .collect::<Vec<_>>();
    let knots = &map.axis.0;
    let py = |at: f64| map.drawing.origin[1] + map.drawing.unit * at;
    let mut start = map.inverse(f64::from(output.origin[1]))?;
    for j in 0..h {
        let y = i32::from(output.origin[1]) + j as i32;
        let dst_y = if integrator.coverage.is_some() {
            u16::try_from(y).map_err(|_| "form coverage destination coordinate overflow")?
        } else {
            0
        };
        let end = map.inverse(f64::from(y) + 1.)?;
        if !start.is_finite() || !end.is_finite() || start >= end {
            return Err("form cannot distinguish adjacent rows".into());
        }
        let from = (start - origin).floor() as usize;
        let to = ((end - origin).ceil() as usize).min(rows.len());
        for (i, row) in rows.iter().enumerate().take(to).skip(from) {
            let Some(strip) = row else {
                continue;
            };
            let src_y = if integrator.coverage.is_some() {
                u16::try_from(i).map_err(|_| "form coverage source coordinate overflow")?
            } else {
                0
            };
            let edge = origin + i as f64;
            let mut a = start.max(edge);
            let stop = end.min(edge + 1.);
            let k = knots.partition_point(|s| py(s.at) <= a);
            for b in knots[k..]
                .iter()
                .map(|s| py(s.at))
                .take_while(|v| *v < stop)
                .chain([stop])
            {
                integrator.band(strip, src_y, dst_y, a, b, 0)?;
                a = b;
            }
        }
        for (i, ink) in integrator.ink.iter_mut().enumerate() {
            let mut pixel = std::mem::take(ink).rgba();
            // Preserve hidden source RGB on an untouched transparent sample.
            if pixel[3] == 0 {
                let old = src.texel(i as i32 + integrator.origin, y);
                if old[3] == 0 {
                    pixel = old;
                }
            }
            output.bytes.extend_from_slice(&pixel);
        }
        start = end;
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn render(
    axis: &Axis,
    drawing: &Drawing,
    src: &Tile,
    sampling: LayerSampling,
    canvas: [u16; 2],
) -> Result<Tile, String> {
    render_traced(axis, drawing, src, sampling, canvas, None)
}

pub(super) fn render_traced(
    axis: &Axis,
    drawing: &Drawing,
    src: &Tile,
    sampling: LayerSampling,
    canvas: [u16; 2],
    trace: Option<&mut Option<NearestRows>>,
) -> Result<Tile, String> {
    render_with_trace(axis, drawing, src, sampling, canvas, trace, false)
}

pub(super) fn render_coverage(
    axis: &Axis,
    drawing: &Drawing,
    src: &Tile,
    sampling: LayerSampling,
    canvas: [u16; 2],
    mut trace: Option<&mut Option<NearestRows>>,
) -> Result<Tile, String> {
    if let Some(slot) = trace.as_deref_mut() {
        *slot = None;
    }
    if sampling != LayerSampling::Linear {
        return Err("form coverage requires linear sampling".into());
    }
    render_with_trace(axis, drawing, src, sampling, canvas, trace, true)
}

fn render_with_trace(
    axis: &Axis,
    drawing: &Drawing,
    src: &Tile,
    sampling: LayerSampling,
    canvas: [u16; 2],
    mut trace: Option<&mut Option<NearestRows>>,
    capture_coverage: bool,
) -> Result<Tile, String> {
    if let Some(slot) = trace.as_deref_mut() {
        *slot = None;
    }
    let map = Map { axis, drawing };
    let (origin, size) = map.bounds(src, canvas)?;
    let pixels = size[0] as usize * size[1] as usize;
    let limit = VoxletLimits::default().max_uncompressed_bytes;
    // The row integrator keeps one Ink scanline and one strip per source row.
    // Trimming compacts in place. Reserve the decoded source separately and
    // allow 4 bytes of output RGBA plus 8 each for PNG and inline encoding.
    let scratch = match sampling {
        LayerSampling::Nearest => 0,
        LayerSampling::Linear => {
            size[0] as usize * size_of::<Ink>()
                + src.size[1] as usize * size_of::<Option<Strip<'_>>>()
        }
    };
    let remaining = limit
        .saturating_sub(src.bytes.len())
        .saturating_sub(scratch);
    if pixels > remaining / (4 + 8 + 8) {
        return Err("form raster workspace exceeds byte budget".into());
    }
    let trace_budget = remaining.saturating_sub(pixels * (4 + 8 + 8));
    let capture = !capture_coverage
        && trace.is_some()
        && sampling == LayerSampling::Nearest
        && trace_budget >= (size[1] as usize).saturating_mul(size_of::<NearestRow>());
    let mut out = Tile {
        origin,
        size,
        bytes: Vec::with_capacity(pixels * 4),
    };
    let mut traced_coverage =
        (capture_coverage && trace.is_some() && sampling == LayerSampling::Linear)
            .then(|| coverage::Coverage::new(trace_budget));
    let traced_rows = if sampling == LayerSampling::Nearest {
        let mut rows = capture.then(|| Vec::with_capacity(size[1] as usize));
        for j in 0..size[1] {
            let y = f64::from(origin[1]) + f64::from(j) + 0.5;
            let yc = map.inverse(y)?;
            let edge = map.row(yc.round())?;
            let source_y = cell(yc.round(), edge.y, y);
            let row = if edge.y == y { edge } else { map.row(yc)? };
            let sample = NearestRow::new(source_y, row.scale, row.shift);
            if let Some(rows) = &mut rows {
                rows.push(sample);
            }
            for i in 0..size[0] {
                let x = f64::from(origin[0]) + f64::from(i) + 0.5;
                out.bytes
                    .extend_from_slice(&src.texel(sample.source_x(x), source_y));
            }
        }
        rows
    } else {
        linear_rows(&map, src, &mut out, limit, traced_coverage.as_mut())?;
        None
    };
    if out.count() == 0 {
        return Err("form removes every occupied source pixel".into());
    }
    let kept = out.trim_growth(src);
    if let Some(slot) = trace {
        if let Some(mut rows) = traced_rows {
            let len = kept.len();
            rows.copy_within(kept, 0);
            rows.truncate(len);
            rows.shrink_to_fit();
            *slot = Some(NearestRows {
                old_origin: src.origin,
                old_size: src.size,
                new_origin: out.origin,
                new_size: out.size,
                rows,
                overrides: Vec::new(),
                resampled: false,
                coverage: None,
            });
        } else if let Some(mut coverage) = traced_coverage {
            coverage.finish(out.origin, out.size)?;
            *slot = Some(NearestRows {
                old_origin: src.origin,
                old_size: src.size,
                new_origin: out.origin,
                new_size: out.size,
                rows: Vec::new(),
                overrides: Vec::new(),
                resampled: false,
                coverage: Some(coverage),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape_math::form::Request;
    use serde_json::json;

    fn draw(padded: bool, sampling: LayerSampling, cx: f64, sx: f64) -> Result<Tile, String> {
        let r:Request=serde_json::from_value(json!({
            "stations":[{"id":"a","at":0,"scale":[sx,1]},{"id":"b","at":7,"scale":[sx,1]}],
            "target":{"kind":"drawing","rep":"art","part":"mark","expected_tile":"a","tile":"b","origin":[cx,0]}
        })).unwrap();
        let axis = Axis::new(&r.stations).unwrap();
        let Some(crate::shape_math::form::Binding::Drawing(d)) = r.target else {
            unreachable!()
        };
        let src = if padded {
            Tile {
                origin: [2, 2],
                size: [4, 1],
                bytes: vec![0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0],
            }
        } else {
            Tile {
                origin: [3, 2],
                size: [1, 1],
                bytes: vec![255; 4],
            }
        };
        render(&axis, &d, &src, sampling, [10, 7])
    }

    #[test]
    fn linear_support_is_independent_of_transparent_tile_padding() {
        let a = draw(false, LayerSampling::Linear, 3., 2.).unwrap();
        let b = draw(true, LayerSampling::Linear, 3., 2.).unwrap();
        let mut mass = 0;
        for y in 0..7 {
            for x in 0..10 {
                assert_eq!(a.texel(x, y), b.texel(x, y), "{x},{y}");
                mass += u32::from(a.texel(x, y)[3]);
            }
        }
        assert_eq!(mass, 510);
    }

    #[test]
    fn reducing_and_shearing_a_thin_mark_integrates_both_rows() {
        let r:Request=serde_json::from_value(json!({
            "stations":[{"id":"a","at":0},{"id":"b","at":1,"to":0.5,"shift":[2,0]},
              {"id":"c","at":2,"to":1,"shift":[4,0]}],
            "target":{"kind":"drawing","rep":"art","part":"mark","expected_tile":"a","tile":"b","origin":[0,0]}
        })).unwrap();
        let axis = Axis::new(&r.stations).unwrap();
        let Some(crate::shape_math::form::Binding::Drawing(d)) = r.target else {
            unreachable!()
        };
        let src = Tile {
            origin: [1, 0],
            size: [1, 2],
            bytes: vec![255; 8],
        };
        let out = render(&axis, &d, &src, LayerSampling::Linear, [8, 4]).unwrap();
        let alpha: Vec<_> = (1..6).map(|x| u32::from(out.texel(x, 0)[3])).collect();
        assert!(alpha.iter().all(|a| *a > 0 && *a < 128), "{alpha:?}");
        assert!(alpha.iter().sum::<u32>().abs_diff(255) <= 2);
    }

    #[test]
    fn moving_a_boundary_preserves_the_entire_neighboring_pixel_rows() {
        let r: Request=serde_json::from_value(json!({
            "stations":[{"id":"top","at":1},{"id":"a","at":1.5,"scale":[0.5,1]},
              {"id":"b","at":2.5,"scale":[0.5,1]},{"id":"end","at":3}],
            "target":{"kind":"drawing","rep":"art","part":"mark","expected_tile":"a","tile":"b","origin":[4,0]}
        })).unwrap();
        let axis = Axis::new(&r.stations).unwrap();
        let Some(crate::shape_math::form::Binding::Drawing(d)) = r.target else {
            unreachable!()
        };
        let src = Tile {
            origin: [1, 0],
            size: [6, 4],
            bytes: (0..24u8).flat_map(|i| [2 + i, 8, 13, 120 + i]).collect(),
        };
        for sampling in [LayerSampling::Linear, LayerSampling::Nearest] {
            let out = render(&axis, &d, &src, sampling, [8, 4]).unwrap();
            for x in 0..8 {
                for y in [0, 3] {
                    assert_eq!(out.texel(x, y), src.texel(x, y));
                }
            }
            assert_ne!(out.texel(1, 1), src.texel(1, 1));
        }
    }

    #[test]
    fn tiny_scale_never_indexes_outside_a_nonzero_origin() {
        let _ = draw(true, LayerSampling::Nearest, 5.5, 1e-10);
        assert!(draw(true, LayerSampling::Nearest, 6., 3.).is_err());
    }

    fn translate(
        src: &Tile,
        sampling: LayerSampling,
        canvas: [u16; 2],
        delta: f64,
    ) -> Result<Tile, String> {
        let r: Request = serde_json::from_value(json!({
            "stations":[{"id":"a","at":0,"to":delta,"shift":[delta,0]},
                        {"id":"b","at":9,"to":9. + delta,"shift":[delta,0]}],
            "target":{"kind":"drawing","rep":"art","part":"mark","expected_tile":"a","tile":"b","origin":[0,0]}
        })).unwrap();
        let axis = Axis::new(&r.stations).unwrap();
        let Some(crate::shape_math::form::Binding::Drawing(d)) = r.target else {
            unreachable!()
        };
        render(&axis, &d, src, sampling, canvas)
    }

    #[test]
    fn nearest_half_pixel_translation_agrees_on_both_axes() {
        let src = Tile {
            origin: [0, 0],
            size: [9, 9],
            bytes: (0..81u8).flat_map(|i| [i, 0, 0, 255]).collect(),
        };
        for delta in [0.5, 0.5 - 1e-9, 0.5 + 1e-9] {
            let out = translate(&src, LayerSampling::Nearest, [10, 10], delta).unwrap();
            let shift = i32::from(delta > 0.5);
            for y in 0..10 {
                for x in 0..10 {
                    assert_eq!(
                        out.texel(x, y),
                        src.texel(x - shift, y - shift),
                        "at {x},{y} with {delta}"
                    );
                }
            }
        }
    }

    #[test]
    fn full_canvas_layers_keep_their_padding_without_allocating_a_canvas_of_ink() {
        let mut src = Tile {
            origin: [0, 0],
            size: [3000, 3000],
            bytes: vec![0; 4 * 3000 * 3000],
        };
        let i = 4 * (1500 * 3000 + 1500);
        src.bytes[i..i + 4].copy_from_slice(&[7, 19, 41, 255]);
        let out = translate(&src, LayerSampling::Linear, [3000, 3000], 1.).unwrap();
        assert_eq!((out.origin, out.size), (src.origin, src.size));
        assert_eq!(out.texel(1500, 1500), [0; 4]);
        assert_eq!(out.texel(1501, 1501), [7, 19, 41, 255]);
        assert_eq!(out.count(), 1);
        drop(out);
        let same = translate(&src, LayerSampling::Nearest, [3000, 3000], 0.1).unwrap();
        assert!(same == src);
    }

    #[test]
    fn distant_mark_does_not_allocate_an_over_budget_output() {
        let src = Tile {
            origin: [0, 0],
            size: [1, 1],
            bytes: vec![255; 4],
        };
        for sampling in [LayerSampling::Linear, LayerSampling::Nearest] {
            let result = translate(&src, sampling, [65535, 600], 599.);
            assert!(result.is_ok());
            let result = translate(&src, sampling, [7000, 7000], 6999.);
            assert!(result.is_err_and(|e| e.contains("workspace")));
        }
    }

    fn nearest_case(stations: serde_json::Value, origin: [f64; 2]) -> (Axis, Drawing) {
        let r: Request = serde_json::from_value(json!({
            "stations": stations,
            "target": {"kind":"drawing","rep":"art","part":"mark","expected_tile":"a","tile":"b","origin":origin}
        }))
        .unwrap();
        let axis = Axis::new(&r.stations).unwrap();
        let Some(crate::shape_math::form::Binding::Drawing(d)) = r.target else {
            unreachable!()
        };
        (axis, d)
    }

    #[test]
    fn nearest_trace_maps_shifted_stretch_and_roundtrips_bits() {
        let (axis, d) = nearest_case(
            json!([{"id":"a","at":0,"scale":[4,0.25]},{"id":"b","at":1,"scale":[4,0.25]}]),
            [6., 1.],
        );
        let src = Tile {
            origin: [5, 1],
            size: [2, 1],
            bytes: vec![8, 9, 10, 127, 45, 46, 47, 255],
        };
        let mut trace = None;
        let out = render_traced(
            &axis,
            &d,
            &src,
            LayerSampling::Nearest,
            [12, 6],
            Some(&mut trace),
        )
        .unwrap();
        let rows = trace.expect("nearest trace");
        assert_eq!((out.origin, out.size), ([2, 1], [8, 1]));
        assert_eq!(
            rows.byte_cost(),
            rows.rows.capacity() * size_of::<NearestRow>()
        );
        let decoded: NearestRows =
            serde_json::from_str(&serde_json::to_string(&rows).unwrap()).unwrap();
        assert_eq!(decoded, rows);
        assert!(decoded.matches(src.origin, src.size, out.origin, out.size));
        for x in 0..8u16 {
            assert_eq!(decoded.source([x, 0]), Some([x / 4, 0]));
        }
        assert_eq!(decoded.source([8, 0]), None);
        let mut linear = Some(rows);
        render_traced(
            &axis,
            &d,
            &src,
            LayerSampling::Linear,
            [12, 6],
            Some(&mut linear),
        )
        .unwrap();
        assert!(linear.is_none());
    }

    #[test]
    fn nearest_trace_matches_half_pixel_ties_and_vertical_trim() {
        let src = Tile {
            origin: [2, 2],
            size: [4, 3],
            bytes: (0..12u8)
                .flat_map(|i| [10 + i * 7, 20 + i * 5, 30 + i * 3, 200])
                .collect(),
        };
        let cases = [
            (
                json!([{"id":"a","at":0,"to":0.5,"shift":[0.5,0]},{"id":"b","at":9,"to":9.5,"shift":[0.5,0]}]),
                [0., 0.],
            ),
            (
                json!([{"id":"a","at":0,"to":-0.5,"shift":[-0.5,0]},{"id":"b","at":9,"to":8.5,"shift":[-0.5,0]}]),
                [0., 0.],
            ),
            (
                json!([{"id":"a","at":0,"to":-0.1,"scale":[1.3,1],"shift":[0.35,0]},{"id":"b","at":3,"to":4.1,"scale":[0.7,1],"shift":[-0.25,0]}]),
                [4., 2.],
            ),
        ];
        for (stations, origin) in cases {
            let (axis, d) = nearest_case(stations, origin);
            let mut trace = None;
            let out = render_traced(
                &axis,
                &d,
                &src,
                LayerSampling::Nearest,
                [16, 16],
                Some(&mut trace),
            )
            .unwrap();
            let rows: NearestRows =
                serde_json::from_str(&serde_json::to_string(&trace.expect("trace")).unwrap())
                    .unwrap();
            assert!(rows.matches(src.origin, src.size, out.origin, out.size));
            for y in 0..out.size[1] as u16 {
                for x in 0..out.size[0] as u16 {
                    let expected = rows.source([x, y]).map_or([0; 4], |[sx, sy]| {
                        src.texel(
                            i32::from(src.origin[0]) + i32::from(sx),
                            i32::from(src.origin[1]) + i32::from(sy),
                        )
                    });
                    assert_eq!(
                        out.texel(
                            i32::from(out.origin[0]) + i32::from(x),
                            i32::from(out.origin[1]) + i32::from(y)
                        ),
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn nearest_trace_refuses_malformed_and_out_of_bounds_rows() {
        let valid = NearestRows {
            old_origin: [5, 1],
            old_size: [2, 1],
            new_origin: [2, 1],
            new_size: [8, 1],
            rows: vec![NearestRow::new(1, 4., -18.)],
            overrides: Vec::new(),
            resampled: false,
            coverage: None,
        };
        assert!(!valid.matches([4, 1], [2, 1], [2, 1], [8, 1]));
        for bad in [
            NearestRows {
                old_size: [0, 1],
                ..valid.clone()
            },
            NearestRows {
                new_origin: [u16::MAX, 1],
                new_size: [1, 1],
                ..valid.clone()
            },
            NearestRows {
                rows: Vec::new(),
                ..valid.clone()
            },
            NearestRows {
                rows: vec![NearestRow::new(1, 0., 0.)],
                ..valid.clone()
            },
            NearestRows {
                rows: vec![NearestRow::new(1, f64::NAN, 0.)],
                ..valid.clone()
            },
            NearestRows {
                rows: vec![NearestRow::new(1, 1., f64::INFINITY)],
                ..valid.clone()
            },
        ] {
            assert!(!bad.matches(bad.old_origin, bad.old_size, bad.new_origin, bad.new_size));
            assert_eq!(bad.source([0, 0]), None);
        }
        for row in [
            NearestRow::new(i32::MIN, 1., 0.),
            NearestRow::new(0, 1., 0.),
            NearestRow::new(1, f64::from_bits(1), 0.),
            NearestRow::new(1, f64::MAX, -f64::MAX),
        ] {
            let oob = NearestRows {
                rows: vec![row],
                ..valid.clone()
            };
            assert_eq!(oob.source([0, 0]), None);
        }
        let mut value = serde_json::to_value(&valid).unwrap();
        value["extra"] = json!(true);
        assert!(serde_json::from_value::<NearestRows>(value).is_err());
    }

    #[test]
    fn local_moves_handles_changed_origins_roundtrip_and_unchanged_row_json() {
        let a = NearestRows::local_moves(
            [4, 3],
            [3, 2],
            [2, 2],
            [6, 4],
            vec![([5, 3], [2, 1]), ([0, 0], [0, 0])],
        )
        .unwrap();
        let b = NearestRows::local_moves(
            [4, 3],
            [3, 2],
            [2, 2],
            [6, 4],
            vec![([0, 0], [0, 0]), ([5, 3], [2, 1])],
        )
        .unwrap();
        assert_eq!(a, b);
        assert!(a.matches([4, 3], [3, 2], [2, 2], [6, 4]));
        assert_eq!(a.source([0, 0]), Some([0, 0]));
        assert_eq!(a.source([5, 3]), Some([2, 1]));
        // Non-override cells keep the same canvas coordinate in the old tile.
        assert_eq!(a.source([2, 1]), Some([0, 0]));
        assert_eq!(a.source([3, 2]), Some([1, 1]));
        assert_eq!(a.source([1, 0]), None);
        assert_eq!(a.source([5, 0]), None);
        assert_eq!(a.source([6, 0]), None);
        assert_eq!(
            a.byte_cost(),
            a.rows.capacity() * size_of::<NearestRow>()
                + a.overrides.capacity() * size_of::<([u16; 2], [u16; 2])>()
        );
        let encoded = serde_json::to_string(&a).unwrap();
        let encoded_val = serde_json::to_value(&a).unwrap();
        assert!(encoded_val.get("resampled").is_none());
        let decoded: NearestRows = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, a);

        // Existing row traces omit overrides and resampled so JSON and digests stay unchanged.
        let plain = NearestRows {
            old_origin: [5, 1],
            old_size: [2, 1],
            new_origin: [2, 1],
            new_size: [8, 1],
            rows: vec![NearestRow::new(1, 4., -18.)],
            overrides: Vec::new(),
            resampled: false,
            coverage: None,
        };
        let plain_val = serde_json::to_value(&plain).unwrap();
        assert!(plain_val.get("overrides").is_none());
        assert!(plain_val.get("resampled").is_none());
        let legacy = json!({
            "old_origin": [5, 1],
            "old_size": [2, 1],
            "new_origin": [2, 1],
            "new_size": [8, 1],
            "rows": [{"source_y": 1, "scale_bits": 4.0f64.to_bits(), "shift_bits": (-18.0f64).to_bits()}]
        });
        assert_eq!(plain_val, legacy);
        let from_legacy: NearestRows = serde_json::from_value(legacy).unwrap();
        assert_eq!(from_legacy, plain);
    }

    #[test]
    fn local_moves_and_matches_reject_malformed_pairs() {
        assert!(NearestRows::local_moves([0, 0], [0, 2], [0, 0], [2, 2], vec![]).is_err());
        assert!(NearestRows::local_moves([0, 0], [2, 2], [u16::MAX, 0], [1, 1], vec![]).is_err());
        assert!(
            NearestRows::local_moves([0, 0], [2, 2], [0, 0], [2, 2], vec![([2, 0], [0, 0])])
                .is_err()
        );
        assert!(
            NearestRows::local_moves([0, 0], [2, 2], [0, 0], [2, 2], vec![([0, 0], [0, 2])])
                .is_err()
        );
        assert!(NearestRows::local_moves(
            [0, 0],
            [2, 2],
            [0, 0],
            [2, 2],
            vec![([1, 0], [0, 0]), ([1, 0], [1, 0])],
        )
        .is_err());
        assert!(NearestRows::local_moves(
            [0, 0],
            [2, 2],
            [0, 0],
            [2, 2],
            vec![([0, 0], [1, 0]), ([1, 0], [1, 0])],
        )
        .is_err());

        let base = NearestRows::local_moves([0, 0], [2, 2], [0, 0], [2, 2], vec![]).unwrap();
        for bad_overrides in [
            vec![([1, 0], [0, 0]), ([0, 0], [1, 0])],
            vec![([0, 0], [0, 0]), ([0, 0], [1, 0])],
            vec![([0, 0], [1, 0]), ([1, 0], [1, 0])],
            vec![([2, 0], [0, 0])],
            vec![([0, 0], [0, 2])],
        ] {
            let bad = NearestRows {
                overrides: bad_overrides,
                ..base.clone()
            };
            assert!(!bad.matches([0, 0], [2, 2], [0, 0], [2, 2]));
        }
        let oob_src = NearestRows {
            overrides: vec![([0, 0], [2, 0])],
            ..base
        };
        assert_eq!(oob_src.source([0, 0]), None);
    }

    #[test]
    fn resampled_allows_duplicate_sources_and_roundtrips_json() {
        let a = NearestRows::resampled(
            [3, 4],
            [4, 3],
            vec![([2, 1], [0, 0]), ([1, 0], [0, 0]), ([3, 2], [2, 1])],
        )
        .unwrap();
        let b = NearestRows::resampled(
            [3, 4],
            [4, 3],
            vec![([1, 0], [0, 0]), ([3, 2], [2, 1]), ([2, 1], [0, 0])],
        )
        .unwrap();
        assert_eq!(a, b);
        assert!(a.matches([3, 4], [4, 3], [3, 4], [4, 3]));
        assert!(!a.matches([2, 4], [4, 3], [3, 4], [4, 3]));
        assert!(!a.matches([3, 4], [4, 3], [3, 4], [3, 3]));
        assert_eq!(a.source([1, 0]), Some([0, 0]));
        assert_eq!(a.source([2, 1]), Some([0, 0]));
        assert_eq!(a.source([3, 2]), Some([2, 1]));
        // Unmodified cells stay on the identity pixel coordinate.
        assert_eq!(a.source([0, 0]), Some([0, 0]));
        assert_eq!(a.source([2, 2]), Some([2, 2]));
        assert_eq!(a.source([4, 0]), None);
        assert_eq!(a.source([0, 3]), None);
        assert_eq!(
            a.byte_cost(),
            a.rows.capacity() * size_of::<NearestRow>()
                + a.overrides.capacity() * size_of::<([u16; 2], [u16; 2])>()
        );
        let value = serde_json::to_value(&a).unwrap();
        assert_eq!(value.get("resampled"), Some(&json!(true)));
        let decoded: NearestRows =
            serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        assert_eq!(decoded, a);
    }

    #[test]
    fn resampled_rejects_duplicate_dest_out_of_range_and_non_identity_rows() {
        assert!(NearestRows::resampled([0, 0], [0, 2], vec![]).is_err());
        assert!(NearestRows::resampled([u16::MAX, 0], [1, 1], vec![]).is_err());
        assert!(NearestRows::resampled([0, 0], [2, 2], vec![([2, 0], [0, 0])]).is_err());
        assert!(NearestRows::resampled([0, 0], [2, 2], vec![([0, 0], [0, 2])]).is_err());
        assert!(
            NearestRows::resampled([0, 0], [2, 2], vec![([1, 0], [0, 0]), ([1, 0], [1, 0])],)
                .is_err()
        );

        let base = NearestRows::resampled([2, 3], [2, 2], vec![([0, 0], [1, 1]), ([1, 0], [1, 1])])
            .unwrap();
        for bad_overrides in [
            vec![([1, 0], [0, 0]), ([0, 0], [0, 0])],
            vec![([0, 0], [0, 0]), ([0, 0], [1, 0])],
            vec![([2, 0], [0, 0])],
            vec![([0, 0], [0, 2])],
        ] {
            let bad = NearestRows {
                overrides: bad_overrides,
                ..base.clone()
            };
            assert!(!bad.matches([2, 3], [2, 2], [2, 3], [2, 2]));
        }
        let oob_src = NearestRows {
            overrides: vec![([0, 0], [2, 0])],
            ..base.clone()
        };
        assert_eq!(oob_src.source([0, 0]), None);

        for bad in [
            NearestRows {
                old_origin: [1, 3],
                ..base.clone()
            },
            NearestRows {
                old_size: [3, 2],
                ..base.clone()
            },
            NearestRows {
                rows: vec![NearestRow::new(3, 2., 0.), NearestRow::new(4, 1., 0.)],
                ..base.clone()
            },
            NearestRows {
                rows: vec![NearestRow::new(4, 1., 0.), NearestRow::new(4, 1., 0.)],
                ..base
            },
        ] {
            assert!(!bad.matches(bad.old_origin, bad.old_size, bad.new_origin, bad.new_size));
            assert_eq!(bad.source([0, 0]), None);
        }
    }

    #[test]
    fn coverage_trace_matches_linear_bytes_and_records_all_contributors() {
        let (axis, d) = nearest_case(
            json!([
                {"id": "a", "at": 0, "to": 0.5, "shift": [-1.5, 0]},
                {"id": "b", "at": 9, "to": 9.5, "shift": [-1.5, 0]}
            ]),
            [0., 0.],
        );
        let src = Tile {
            origin: [3, 2],
            size: [4, 2],
            bytes: vec![
                0, 0, 0, 0, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 255, 255, 0, 0, 0, 0,
            ],
        };
        let standard = render(&axis, &d, &src, LayerSampling::Linear, [12, 8]).unwrap();
        let untraced =
            render_coverage(&axis, &d, &src, LayerSampling::Linear, [12, 8], None).unwrap();
        assert!(untraced == standard);
        assert!(render_coverage(&axis, &d, &src, LayerSampling::Nearest, [12, 8], None).is_err());

        let mut trace = None;
        let out = render_coverage(
            &axis,
            &d,
            &src,
            LayerSampling::Linear,
            [12, 8],
            Some(&mut trace),
        )
        .unwrap();
        assert!(out == standard);
        assert_eq!((out.origin, out.size), ([2, 2], [5, 3]));

        let rows = trace.expect("coverage trace");
        assert!(rows.is_coverage());
        assert!(rows.matches(src.origin, src.size, out.origin, out.size));
        assert_eq!(rows.source([1, 1]), None);
        assert!(rows.byte_cost() > 0);
        let decoded: NearestRows =
            serde_json::from_str(&serde_json::to_string(&rows).unwrap()).unwrap();
        assert_eq!(decoded, rows);

        type ExpectedContributors = ([u16; 2], &'static [[u16; 2]]);
        let expected: &[ExpectedContributors] = &[
            ([0, 0], &[[1, 0]]),
            ([1, 0], &[[1, 0], [2, 0]]),
            ([2, 0], &[[2, 0]]),
            ([0, 1], &[[1, 0]]),
            ([1, 1], &[[1, 0], [2, 0], [2, 1]]),
            ([2, 1], &[[2, 0], [2, 1]]),
            ([1, 2], &[[2, 1]]),
            ([2, 2], &[[2, 1]]),
            ([3, 0], &[]),
            ([5, 0], &[]),
        ];
        for &(dst, want) in expected {
            let got: Vec<[u16; 2]> = decoded.contributors(dst).collect();
            assert_eq!(got, want, "dst {dst:?}");
        }

        for bad in [
            NearestRows {
                rows: vec![NearestRow::new(2, 1., 0.)],
                ..rows.clone()
            },
            NearestRows {
                overrides: vec![([0, 0], [1, 0])],
                ..rows.clone()
            },
            NearestRows {
                resampled: true,
                ..rows
            },
        ] {
            assert!(!bad.matches(src.origin, src.size, out.origin, out.size));
            assert_eq!(bad.contributors([1, 1]).next(), None);
        }
    }
}
