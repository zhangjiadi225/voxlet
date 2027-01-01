//! Convert aligned RGBA planes into ordinary named particle patches. A mask
//! supplies exact point IDs. Selection and completion belong to the surface editor.
mod identity;
mod segments;
pub use identity::{IdentityImport, SourceLayer};
pub use segments::Segment;

use crate::{
    entity::{Change, Document, Edit, Part, Representation, AUTHORING_VERSION},
    media::storage::check_id,
    pipelines::surface::{Material, Node, OrientedPoint, Patch, Shape, SurfaceModel, SurfaceSplit},
};
use image::RgbaImage;
use serde::Deserialize;
use std::collections::BTreeMap;
use voxlet_format::VoxletLimits;

/// Image strings are resolved by the caller (local files or row-major RGBA hex).
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LayerInput {
    /// Aligned, externally labelled planes in back-to-front order.
    Segments { parts: Vec<Segment> },
    Layers {
        layers: Vec<String>,
        max_edge: Option<u16>,
    },
    Image {
        image: String,
        seed: [u32; 2],
        tolerance: Option<u16>,
        pivot: Option<[f32; 2]>,
    },
    Mask {
        image: String,
        mask: String,
        #[serde(default)]
        channel: MaskChannel,
        pivot: Option<[f32; 2]>,
    },
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskChannel {
    #[default]
    Luma,
    Alpha,
}

pub struct LayerImport {
    pub canvas: [u32; 2],
    pub partial_alpha: usize,
    pub candidate: Document,
}

impl LayerImport {
    pub fn source_point_counts(&self) -> BTreeMap<&str, BTreeMap<&str, usize>> {
        let Some(Representation::Surface(model)) = self.candidate.representations.get("dots")
        else {
            return BTreeMap::new();
        };
        model
            .nodes
            .iter()
            .map(|(id, node)| (id.as_str(), node.source_point_counts()))
            .collect()
    }
}

impl LayerInput {
    /// Validate before allocating decoded planes. All inputs share one sampling grid.
    pub fn dimensions(&self, size: [u32; 2]) -> Result<[u32; 2], String> {
        let [w, h] = size;
        if w == 0
            || h == 0
            || w.max(h) > u32::from(u16::MAX)
            || u64::from(w) * u64::from(h)
                > (VoxletLimits::default().max_uncompressed_bytes / 32) as u64
        {
            return Err("invalid or oversized input plane".into());
        }
        if let Self::Layers {
            max_edge: Some(edge),
            ..
        } = self
        {
            if *edge == 0 {
                return Err("max_edge must be positive".into());
            }
            let longest = w.max(h);
            if u32::from(*edge) < longest {
                return Ok(size.map(|n| ((n * u32::from(*edge) + longest / 2) / longest).max(1)));
            }
        }
        Ok(size)
    }

    pub fn from_hex(
        &self,
        entity_id: String,
        license: String,
        size: [u32; 2],
    ) -> Result<LayerImport, String> {
        self.dimensions(size)?;
        self.import(entity_id, license, |data| super::decode_hex(size, data))
    }

    pub fn from_hex_identity(
        &self,
        entity_id: String,
        license: String,
        size: [u32; 2],
    ) -> Result<IdentityImport, String> {
        self.dimensions(size)?;
        self.import_identity(entity_id, license, |data| super::decode_hex(size, data))
    }

    pub fn import(
        &self,
        entity_id: String,
        license: String,
        read: impl FnMut(&str) -> Result<RgbaImage, String>,
    ) -> Result<LayerImport, String> {
        Ok(self.import_inner(entity_id, license, read, None)?.0)
    }

    pub fn import_identity(
        &self,
        entity_id: String,
        license: String,
        read: impl FnMut(&str) -> Result<RgbaImage, String>,
    ) -> Result<IdentityImport, String> {
        if matches!(
            self,
            Self::Segments { parts } if parts.iter().any(|p| p.tile_size.is_some())
        ) {
            return Err("identity import does not support tiled segments".into());
        }
        let mut trace = identity::Capture::default();
        let (split, source_size) = self.import_inner(entity_id, license, read, Some(&mut trace))?;
        trace.finish(split, source_size)
    }

    fn import_inner(
        &self,
        entity_id: String,
        license: String,
        mut read: impl FnMut(&str) -> Result<RgbaImage, String>,
        mut trace: Option<&mut identity::Capture>,
    ) -> Result<(LayerImport, [u32; 2]), String> {
        check_id(&entity_id).map_err(|e| e.to_string())?;
        let count = match self {
            Self::Segments { parts } => parts.len(),
            Self::Layers { layers, .. } => layers.len(),
            Self::Image { .. } | Self::Mask { .. } => 1,
        };
        let limits = VoxletLimits::default();
        if count == 0 || count > limits.max_surfels {
            return Err("empty or oversized layer stack".into());
        }
        let mut source_size = None;
        let mut load = |name: &str| {
            let image = read(name)?;
            let size = [image.width(), image.height()];
            if *source_size.get_or_insert(size) != size {
                return Err("all input planes must have identical dimensions".to_owned());
            }
            let [w, h] = self.dimensions(size)?;
            if size == [w, h] {
                Ok(image)
            } else {
                Ok(image::imageops::resize(
                    &image,
                    w,
                    h,
                    image::imageops::FilterType::Nearest,
                ))
            }
        };
        // Check alignment even when the source happens to be fully transparent.
        let mask = match self {
            Self::Mask { mask, channel, .. } => Some((load(mask)?, *channel)),
            _ => None,
        };
        let mut counts = PlaneCounts {
            remaining: limits.max_surfel_points_per_frame,
            partial_alpha: 0,
        };
        let mut nodes = BTreeMap::new();
        let mut parts = BTreeMap::new();
        let mut canvas = [0; 2];
        let mut edit = None;
        for i in 0..count {
            let path = match self {
                Self::Segments { parts: specs } => {
                    let spec = &specs[i];
                    canvas = spec.insert(
                        i,
                        &mut load,
                        &mut counts,
                        &mut parts,
                        &mut nodes,
                        trace.as_deref_mut(),
                    )?;
                    continue;
                }
                Self::Layers { layers, .. } => &layers[i],
                Self::Image { image, .. } | Self::Mask { image, .. } => image,
            };
            let image = load(path)?;
            canvas = [image.width(), image.height()];
            let Some(node) = plane(&image, i, &mut counts)? else {
                continue;
            };
            let id = format!("layer{i}");
            if let Some(trace) = trace.as_deref_mut() {
                trace.record(i, &id, &image);
            }
            if let Some(split) = self.selection(&image, mask.as_ref(), &node)? {
                if let Some(trace) = trace.as_deref_mut() {
                    trace.record_split(&id, &split.new_part);
                }
                edit = Some(Edit {
                    part: id.clone(),
                    change: Change::Split(split),
                });
            }
            parts.insert(id.clone(), Part::layer("layer", None));
            nodes.insert(id, node);
        }
        if nodes.is_empty() {
            return Err("no visible samples in the layer stack".into());
        }
        if matches!(self, Self::Segments { .. }) {
            // Input pivots live on the common canvas. The rig stores parent-local offsets.
            let origins: BTreeMap<_, _> =
                nodes.iter().map(|(id, n)| (id.clone(), n.offset)).collect();
            for (id, node) in &mut nodes {
                if let Some(parent) = &parts[id].parent {
                    let base = origins
                        .get(parent)
                        .ok_or_else(|| format!("{id}: unknown parent {parent}"))?;
                    node.offset = std::array::from_fn(|j| node.offset[j] - base[j]);
                }
            }
        }
        let model = SurfaceModel {
            spacing: 1.,
            double_sided: true,
            nodes,
            morph_targets: BTreeMap::new(),
            materials: BTreeMap::new(),
        };
        let mut candidate = Document {
            schema_version: AUTHORING_VERSION,
            entity_id,
            license,
            display_name: String::new(),
            tags: vec![],
            parts,
            actions: BTreeMap::new(),
            action_provenance: BTreeMap::new(),
            model_provenance: None,
            sockets: Default::default(),
            params: BTreeMap::new(),
            drivers: BTreeMap::new(),
            direction_variants: BTreeMap::new(),
            representations: BTreeMap::from([("dots".into(), Representation::Surface(model))]),
        };
        candidate.validate()?;

        if let Some(edit) = edit {
            candidate = candidate.edited("dots", &[edit])?;
        }
        Ok((
            LayerImport {
                canvas,
                partial_alpha: counts.partial_alpha,
                candidate,
            },
            source_size.unwrap_or(canvas),
        ))
    }

    fn selection(
        &self,
        image: &RgbaImage,
        mask: Option<&(RgbaImage, MaskChannel)>,
        node: &Node,
    ) -> Result<Option<SurfaceSplit>, String> {
        let (seed, tolerance, pivot) = match self {
            Self::Image {
                seed: [x, y],
                tolerance,
                pivot,
                ..
            } => (Some(format!("p{x}_{y}")), *tolerance, *pivot),
            Self::Mask { pivot, .. } => (None, None, *pivot),
            Self::Layers { .. } | Self::Segments { .. } => return Ok(None),
        };
        let (w, h) = (image.width() as f32, image.height() as f32);
        if pivot.is_some_and(|[x, y]| !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y)) {
            return Err("pivot outside the input canvas".into());
        }
        let ids = mask.map(|(plane, channel)| {
            plane
                .enumerate_pixels()
                .filter(|(x, y, p)| image[(*x, *y)][3] != 0 && channel.selected(p))
                .map(|(x, y, _)| format!("p{x}_{y}"))
                .collect()
        });
        Ok(Some(SurfaceSplit {
            patch: "ink".into(),
            new_part: "target".into(),
            radius: None,
            seed,
            ids,
            selection: None,
            tolerance,
            pivot: pivot
                .map(|[x, y]| [x - w / 2. - node.offset[0], 0., h / 2. - y - node.offset[2]]),
        }))
    }
}

struct PlaneCounts {
    remaining: usize,
    partial_alpha: usize,
}

/// Place the joint at the visible bounds center and preserve canvas alignment.
/// Check the particle budget before allocating a map of named points.
fn plane(
    image: &RgbaImage,
    depth: usize,
    counts: &mut PlaneCounts,
) -> Result<Option<Node>, String> {
    let (mut left, mut top) = image.dimensions();
    let (mut right, mut bottom) = (0, 0);
    let mut count = 0;
    let visible = || image.enumerate_pixels().filter(|(_, _, px)| px[3] != 0);
    for (x, y, px) in visible() {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
        count += 1;
        counts.partial_alpha += usize::from(px[3] != 255);
    }
    if count == 0 {
        return Ok(None);
    }
    if count > VoxletLimits::default().max_surfel_points_per_asset || count > counts.remaining {
        return Err("surface budget exceeded, reduce layer resolution".into());
    }
    counts.remaining -= count;
    let cx = (left + right) as f32 / 2.;
    let cy = (top + bottom) as f32 / 2.;
    let material = Material {
        rgb: [255; 3],
        roughness: 1.,
        emissive: 0.,
        metallic: 0.,
    };
    let points = visible()
        .map(|(x, y, px)| {
            let [r, g, b, a] = px.0;
            let point = OrientedPoint {
                pos: [x as f32 + 0.5 - cx, 0., cy - y as f32 - 0.5],
                normal: [0., -1., 0.],
                // Surface materials carry RGB. Approximate opacity with disc area.
                radius: 0.79 * (f32::from(a) / 255.).sqrt(),
                material: Some(Material {
                    rgb: [r, g, b],
                    ..material
                }),
            };
            (format!("p{x}_{y}"), point)
        })
        .collect();
    let patch = Patch {
        center: [0.; 3],
        rotation_deg: [0.; 3],
        material,
        shape: Shape::Points { points },
        strokes: vec![],
        spacing: None,
    };
    Ok(Some(Node {
        offset: [
            cx - image.width() as f32 / 2.,
            -1.75 * depth as f32,
            image.height() as f32 / 2. - cy,
        ],
        axis: Some([0., 1., 0.]),
        binding: Default::default(),
        anchors: BTreeMap::new(),
        patches: BTreeMap::from([("ink".into(), patch)]),
    }))
}
