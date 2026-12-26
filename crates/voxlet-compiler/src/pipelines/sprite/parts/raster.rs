//! Bounds only prune empty intervals. Inverse mapping, blend order and the
//! attribution of translucent contributors use the same pixel centers.
use super::{straight_rgba, Colors, Projection};
use crate::media::composite_linear;
use glam::Vec2;
use image::{Rgba, RgbaImage};
use std::collections::BTreeSet;
use voxlet_format::{
    media::{BlendMode, ColorSpaceTag},
    VoxletLimits,
};

/// Budget retained frames and variable-length ownership data separately.
/// A layer consumes one header per pose, then only the intervals it owns.
pub(crate) struct Budget(usize);
impl Budget {
    pub(crate) fn new([w, h]: [u16; 2], poses: usize, layers: usize) -> Result<Self, String> {
        let mut budget = Self(VoxletLimits::default().max_uncompressed_bytes);
        let pixels = usize::from(w) * usize::from(h);
        // Keep the estimates independent of host pointer width.
        budget.charge(
            pixels
                .saturating_mul(4)
                .saturating_add(layers.saturating_mul(256))
                .saturating_mul(poses),
        )?;
        Ok(budget)
    }
    pub(crate) fn charge(&mut self, bytes: usize) -> Result<(), String> {
        self.0 = self
            .0
            .checked_sub(bytes)
            .ok_or("pixel frames and ownership maps exceed the workspace budget")?;
        Ok(())
    }
    pub(super) fn remaining(&self) -> usize {
        self.0
    }
}

pub(super) struct Bounds {
    start: [u16; 2],
    end: [u16; 2],
}

impl Bounds {
    pub(super) fn empty(canvas: [u16; 2]) -> Self {
        Self {
            start: canvas,
            end: [0; 2],
        }
    }
    pub(super) fn include(&mut self, p: Vec2, canvas: [u16; 2]) {
        // A rotated unit cell extends at most sqrt(0.5) from its center.
        for (axis, limit) in canvas.into_iter().enumerate() {
            self.start[axis] = self.start[axis].min((p[axis] - 1.).floor() as u16);
            self.end[axis] = self.end[axis].max(((p[axis] + 1.).ceil() as u16).min(limit));
        }
    }
}

type Edge = (u16, usize, bool);

fn sweep(
    edges: &[Edge],
    mut span: impl FnMut(std::ops::Range<u16>, &BTreeSet<usize>) -> Result<(), String>,
) -> Result<(), String> {
    let mut active = BTreeSet::new();
    let mut start = 0;
    for &(edge, index, enter) in edges {
        if start < edge && !active.is_empty() {
            span(start..edge, &active)?;
        }
        if enter {
            active.insert(index);
        } else {
            active.remove(&index);
        }
        start = edge;
    }
    Ok(())
}

/// Sweep occupied rows, then columns. Keep indices ordered so the first
/// opaque contributor masks the same layers as a full canvas walk.
pub(super) fn draw(
    image: &mut RgbaImage,
    layers: &mut [Projection<'_>],
    colors: &Colors,
    budget: &mut Budget,
) -> Result<(), String> {
    let mut rows = Vec::with_capacity(2 * layers.len());
    let mut columns = Vec::with_capacity(2 * layers.len());
    let mut hits = Vec::with_capacity(layers.len());
    for (i, layer) in layers.iter().enumerate() {
        let Bounds {
            start: [left, top],
            end: [right, bottom],
        } = layer.bounds;
        if left < right && top < bottom {
            rows.push((top, i, true));
            rows.push((bottom, i, false));
        }
    }
    rows.sort_unstable();
    sweep(&rows, |range, indices| {
        columns.clear();
        for &i in indices {
            let bounds = &layers[i].bounds;
            columns.push((bounds.start[0], i, true));
            columns.push((bounds.end[0], i, false));
        }
        columns.sort_unstable();
        for y in range {
            sweep(&columns, |span, active| {
                for x in span {
                    if let Some(color) =
                        color_at([x, y], layers, active, colors, budget, &mut hits)?
                    {
                        image.put_pixel(x.into(), y.into(), color);
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    })
}

fn color_at(
    [x, y]: [u16; 2],
    layers: &mut [Projection<'_>],
    active: &BTreeSet<usize>,
    colors: &Colors,
    budget: &mut Budget,
    hits: &mut Vec<[u8; 4]>,
) -> Result<Option<Rgba<u8>>, String> {
    let center = Vec2::new(f32::from(x) + 0.5, f32::from(y) + 0.5);
    hits.clear();
    let mut cover: Option<&str> = None;
    for &i in active.iter().rev() {
        let surface = &mut layers[i];
        let Some(rgba) = surface.sample(center, colors) else {
            continue;
        };
        surface.region.projected += 1;
        if let Some(front) = cover {
            if !surface.region.occluded_by.contains(front) {
                budget.charge(front.len() + 32)?;
                surface.region.occluded_by.insert(front.to_owned());
            }
            continue;
        }
        surface.region.cover(x, y, budget)?;
        hits.push(rgba);
        if rgba[3] == 255 {
            cover = Some(surface.layer.part.as_str());
        }
    }
    Ok(Some(match hits.as_slice() {
        [] => return Ok(None),
        [only] => Rgba(*only),
        _ => straight_rgba(hits.iter().rev().fold([0.; 4], |dst, src| {
            composite_linear(dst, *src, ColorSpaceTag::Srgb, 1., BlendMode::Over)
        })),
    }))
}
