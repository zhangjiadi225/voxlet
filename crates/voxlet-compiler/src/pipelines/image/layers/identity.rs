//! Sample-level source evidence captured during aligned RGBA layer import.
mod drawing;

use super::LayerImport;
use crate::{
    entity::Representation,
    pipelines::surface::{OrientedPoint, Patch, Shape, SurfaceModel},
};
use image::RgbaImage;
use std::collections::BTreeMap;
use std::fmt::Write;

type Plane = (String, usize, Vec<([u16; 2], [u8; 4])>);

/// Verified sample-level source evidence for one imported layer.
///
/// Layers are emitted in deterministic input order; when an explicit split occurs,
/// the split child immediately follows its parent with the same `input_index`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLayer {
    /// Part identifier shared across `"dots"` and `"front"`.
    pub part: String,
    /// Zero-based index of the source input plane this layer came from.
    pub input_index: usize,
    /// Top-left `[x, y]` origin of this layer's tight RGBA tile in sampled canvas coordinates.
    pub origin: [u16; 2],
    /// Non-transparent sampled `[x, y]` canvas coordinates in row-major (`y` outer, `x` inner) order.
    pub samples: Vec<[u16; 2]>,
}

/// Result of an identity-preserving aligned RGBA import, pairing the compiled candidate
/// document with verified per-layer source evidence.
pub struct IdentityImport {
    split: LayerImport,
    source_size: [u32; 2],
    layers: Vec<SourceLayer>,
}

impl IdentityImport {
    /// Borrow the underlying [`LayerImport`] result.
    pub fn split(&self) -> &LayerImport {
        &self.split
    }

    /// Consume this wrapper and return the underlying [`LayerImport`].
    pub fn into_split(self) -> LayerImport {
        self.split
    }

    /// Original `[width, height]` of the input planes before any `max_edge` downsampling.
    pub fn source_size(&self) -> [u32; 2] {
        self.source_size
    }

    /// Verified source layers in deterministic input order (any split child immediately
    /// follows its parent).
    pub fn layers(&self) -> &[SourceLayer] {
        &self.layers
    }
}

#[derive(Default)]
pub(super) struct Capture {
    planes: Vec<Plane>,
    split: Option<(String, String)>,
}

impl Capture {
    pub(super) fn record(&mut self, input_index: usize, part: &str, image: &RgbaImage) {
        // `enumerate_pixels` walks row-major (y outer, x inner), preserving sampled xy order.
        let samples = image
            .enumerate_pixels()
            .filter(|(_, _, px)| px[3] != 0)
            .map(|(x, y, px)| ([x as u16, y as u16], px.0))
            .collect();
        self.planes.push((part.to_owned(), input_index, samples));
    }

    pub(super) fn record_split(&mut self, parent: &str, child: &str) {
        self.split = Some((parent.to_owned(), child.to_owned()));
    }

    pub(super) fn finish(
        mut self,
        mut split: LayerImport,
        source_size: [u32; 2],
    ) -> Result<IdentityImport, String> {
        if self.planes.is_empty() {
            return Err("no visible samples recorded for identity import".into());
        }
        let Some(Representation::Surface(model)) = split.candidate.representations.get("dots")
        else {
            return Err("identity import requires a dots surface representation".into());
        };
        if let Some((parent, child)) = self.split.take() {
            if parent == child
                || split
                    .candidate
                    .parts
                    .get(child.as_str())
                    .and_then(|part| part.parent.as_deref())
                    != Some(parent.as_str())
            {
                return Err(format!("{child}: invalid split parent {parent}"));
            }
            if self.planes.iter().any(|(part, ..)| part == &child) {
                return Err(format!("{child}: duplicate split child"));
            }
            let pos = self
                .planes
                .iter()
                .position(|(part, ..)| part == &parent)
                .ok_or_else(|| format!("{parent}: missing split source for {child}"))?;
            let (_, child_points) = ink_patch(model, &child)?;
            let (mut parent_samples, mut child_samples) = (Vec::new(), Vec::new());
            let mut point_id = String::with_capacity(16);
            for sample in std::mem::take(&mut self.planes[pos].2) {
                point_id.clear();
                let _ = write!(&mut point_id, "p{}_{}", sample.0[0], sample.0[1]);
                if child_points.contains_key(&point_id) {
                    child_samples.push(sample);
                } else {
                    parent_samples.push(sample);
                }
            }
            let input_index = self.planes[pos].1;
            self.planes[pos].2 = parent_samples;
            self.planes
                .insert(pos + 1, (child, input_index, child_samples));
        }
        if split.candidate.parts.len() != self.planes.len()
            || model.nodes.len() != self.planes.len()
        {
            return Err("dots parts do not match recorded identity owners".into());
        }
        for (part, _, samples) in &self.planes {
            verify_plane(part, samples, ink_patch(model, part)?)?;
        }

        let layers = drawing::attach(&mut split.candidate, split.canvas, &self.planes)?;
        Ok(IdentityImport {
            split,
            source_size,
            layers,
        })
    }
}

fn ink_patch<'a>(
    model: &'a SurfaceModel,
    part: &str,
) -> Result<(&'a Patch, &'a BTreeMap<String, OrientedPoint>), String> {
    let node = model
        .nodes
        .get(part)
        .ok_or_else(|| format!("{part}: missing surface node"))?;
    let patch = node
        .patches
        .get("ink")
        .ok_or_else(|| format!("{part}: missing ink patch"))?;
    let Shape::Points { points } = &patch.shape else {
        return Err(format!("{part}: ink patch must use point samples"));
    };
    if points.is_empty() {
        return Err(format!("{part}: empty ink patch"));
    }
    Ok((patch, points))
}

fn verify_plane(
    part: &str,
    samples: &[([u16; 2], [u8; 4])],
    (patch, points): (&Patch, &BTreeMap<String, OrientedPoint>),
) -> Result<(), String> {
    let mut point_id = String::with_capacity(16);
    for &([x, y], rgba) in samples {
        point_id.clear();
        let _ = write!(&mut point_id, "p{x}_{y}");
        let point = points
            .get(&point_id)
            .ok_or_else(|| format!("{part}: missing ink point {point_id}"))?;
        let actual = point.material.unwrap_or(patch.material).rgb;
        let expected = [rgba[0], rgba[1], rgba[2]];
        if actual != expected {
            return Err(format!(
                "{part}/{point_id}: surface material RGB {actual:?} disagrees with source {expected:?}"
            ));
        }
    }
    if samples.len() != points.len() {
        return Err(format!("{part}: unconsumed ink points"));
    }
    Ok(())
}
