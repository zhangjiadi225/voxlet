//! An external segmenter supplies ownership. Preserve that decision when
//! overlapping planes are assembled, even when an entire object is hidden.
use super::{identity::Capture, plane, MaskChannel, Node, Part, Patch, PlaneCounts, Shape};
use glam::Vec3;
use image::{Pixel, RgbaImage};
use serde::Deserialize;
use std::collections::BTreeMap;
use voxlet_format::VoxletLimits;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub id: String,
    pub role: String,
    pub parent: Option<String>,
    /// Canvas coordinates, measured from the upper left.
    pub pivot: Option<[f32; 2]>,
    pub image: String,
    pub mask: Option<String>,
    #[serde(default)]
    pub channel: MaskChannel,
    /// Optional backing artwork. Authored pixels always win.
    pub fill: Option<String>,
    /// Split a large region into independent children on the canvas grid.
    pub tile_size: Option<u16>,
}

impl Segment {
    pub(super) fn insert(
        &self,
        depth: usize,
        load: &mut impl FnMut(&str) -> Result<RgbaImage, String>,
        counts: &mut PlaneCounts,
        parts: &mut BTreeMap<String, Part>,
        nodes: &mut BTreeMap<String, Node>,
        trace: Option<&mut Capture>,
    ) -> Result<[u32; 2], String> {
        let mut image = load(&self.image)?;
        let (w, h) = image.dimensions();
        if self.tile_size == Some(0)
            || parts.contains_key(&self.id)
            || parts.len() >= VoxletLimits::default().max_surfels
        {
            return Err(format!(
                "{}: duplicate part, too many parts or invalid tile_size",
                self.id
            ));
        }
        if let Some(path) = &self.mask {
            let mask = load(path)?;
            for (p, m) in image.pixels_mut().zip(mask.pixels()) {
                if !self.channel.selected(m) {
                    p[3] = 0;
                }
            }
        }
        let mut art = plane(&image, depth, counts)?;
        if let Some(trace) = trace {
            trace.record(depth, &self.id, &image);
        }
        if let Some(path) = &self.fill {
            let mut fill = load(path)?;
            for (p, ink) in fill.pixels_mut().zip(image.pixels()) {
                if ink[3] != 0 {
                    p[3] = 0;
                }
            }
            if let Some(mut backing) = plane(&fill, depth, counts)? {
                let mut patch = backing.patches.remove("ink").unwrap();
                let center = Vec3::from(backing.offset);
                let node = art.get_or_insert(backing);
                patch.center = (center - Vec3::from(node.offset)).to_array();
                node.patches.insert("inferred".into(), patch);
            }
        }
        let mut node = art.ok_or_else(|| format!("{}: empty selection", self.id))?;
        let center = Vec3::from(node.offset);
        let origin = match self.pivot {
            None => center,
            Some([x, y]) if (0.0..=w as f32).contains(&x) && (0.0..=h as f32).contains(&y) => {
                Vec3::new(x - w as f32 * 0.5, center.y, h as f32 * 0.5 - y)
            }
            _ => return Err(format!("{}: pivot outside the source canvas", self.id)),
        };
        node.offset = origin.to_array();
        for patch in node.patches.values_mut() {
            patch.center = (Vec3::from(patch.center) + center - origin).to_array();
        }
        if let Some(edge) = self.tile_size {
            let max_parts = VoxletLimits::default().max_surfels;
            let mut tiles = BTreeMap::<(u32, u32), Node>::new();
            for (name, mut patch) in std::mem::take(&mut node.patches) {
                let Shape::Points { points } = &mut patch.shape else {
                    unreachable!()
                };
                // Group a patch once. No copying of samples or patch names per point.
                let mut groups = BTreeMap::new();
                for (id, sample) in std::mem::take(points) {
                    let p = Vec3::from(sample.pos) + Vec3::from(patch.center) + origin;
                    let x = (p.x + w as f32 * 0.5) as u32 / u32::from(edge);
                    let y = (h as f32 * 0.5 - p.z) as u32 / u32::from(edge);
                    groups
                        .entry((x, y))
                        .or_insert_with(BTreeMap::new)
                        .insert(id, sample);
                    if parts.len() + groups.len() + 1 > max_parts {
                        return Err("too many particle tiles, increase tile_size".into());
                    }
                }
                for (key, points) in groups {
                    let tile = tiles.entry(key).or_insert_with(|| node.clone());
                    tile.patches.insert(
                        name.clone(),
                        Patch {
                            shape: Shape::Points { points },
                            ..patch.clone()
                        },
                    );
                }
                if parts.len() + tiles.len() + 1 > max_parts {
                    return Err("too many particle tiles, increase tile_size".into());
                }
            }
            for ((x, y), tile) in tiles {
                let id = format!("{}.tile.{x}.{y}", self.id);
                if nodes.insert(id.clone(), tile).is_some() {
                    return Err(format!("duplicate tile ID {id}"));
                }
                parts.insert(id, Part::layer("tile", Some(self.id.clone())));
            }
        }
        parts.insert(
            self.id.clone(),
            Part::layer(&self.role, self.parent.clone()),
        );
        nodes.insert(self.id.clone(), node);
        Ok([w, h])
    }
}

impl MaskChannel {
    /// Shared by source import and provider mask preparation.
    pub fn selected(self, pixel: &image::Rgba<u8>) -> bool {
        pixel[3] >= 128 && (matches!(self, Self::Alpha) || pixel.to_luma()[0] >= 128)
    }
}
