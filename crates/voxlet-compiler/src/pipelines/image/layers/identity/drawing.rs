//! Attach a live `"front"` pixel representation aligned with the `"dots"` surface.

use super::{Plane, SourceLayer};
use crate::entity::{Document, Representation};
use crate::pipelines::sprite::parts::{LayerSource, LiveArt, PixelArt, PngTile};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_format::{LayerSampling, VoxletLimits};

/// Build a nearest-sampled live `"front"` representation from aligned visible planes.
pub(super) fn attach(
    doc: &mut Document,
    canvas: [u32; 2],
    planes: &[Plane],
) -> Result<Vec<SourceLayer>, String> {
    let w = u16::try_from(canvas[0]).map_err(|_| "invalid live canvas dimensions".to_string())?;
    let h = u16::try_from(canvas[1]).map_err(|_| "invalid live canvas dimensions".to_string())?;
    let max_bytes = VoxletLimits::default().max_uncompressed_bytes;
    if w == 0
        || h == 0
        || usize::from(w)
            .checked_mul(usize::from(h))
            .is_none_or(|px| px >= max_bytes / 4)
    {
        return Err("invalid live canvas dimensions".into());
    }
    if doc.representations.contains_key("front") {
        return Err("front representation already exists".into());
    }
    if planes.is_empty() || planes.len() != doc.parts.len() || planes.len() > u16::MAX as usize {
        return Err("expected one live layer per part and at most 65535 tiles".into());
    }

    let globals = global_offsets(doc)?;
    let mut seen = BTreeSet::new();
    let mut bounds = Vec::with_capacity(planes.len());
    let mut remaining = max_bytes;

    // Validate part coverage, sample bounds, and total raw tile bytes before allocating pixels.
    for (part, _, pixels) in planes {
        if !doc.parts.contains_key(part) || !seen.insert(part.as_str()) {
            return Err(format!("unknown or duplicate live layer {part}"));
        }
        if pixels.is_empty() {
            return Err(format!("{part}: empty ink cannot build live tile"));
        }
        let (mut min_x, mut min_y) = (u16::MAX, u16::MAX);
        let (mut max_x, mut max_y) = (0u16, 0u16);
        for &([x, y], px) in pixels {
            if x >= w || y >= h {
                return Err(format!("{part}: sample outside canvas"));
            }
            if px[3] == 0 {
                return Err(format!("{part}: transparent sample in visible plane"));
            }
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        let tile_w = u32::from(max_x - min_x) + 1;
        let tile_h = u32::from(max_y - min_y) + 1;
        let tile_bytes = (tile_w as usize)
            .checked_mul(tile_h as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| format!("{part}: live tile dimensions overflow"))?;
        remaining = remaining
            .checked_sub(tile_bytes)
            .ok_or("RGBA tiles exceed byte budget")?;
        bounds.push((min_x, min_y, tile_w, tile_h, tile_bytes));
    }

    let mut tiles = BTreeMap::new();
    let mut layers = Vec::with_capacity(planes.len());
    let mut sources = Vec::with_capacity(planes.len());

    for ((part, input_index, pixels), (min_x, min_y, tile_w, tile_h, tile_bytes)) in
        planes.iter().zip(bounds)
    {
        let mut rgba = vec![0u8; tile_bytes];
        let stride = tile_w as usize;
        for &([x, y], px) in pixels {
            let offset = (usize::from(y - min_y) * stride + usize::from(x - min_x)) * 4;
            rgba[offset..offset + 4].copy_from_slice(&px);
        }
        let origin = [min_x, min_y];
        let tile = PngTile::from_rgba(tile_w, tile_h, &rgba, origin)?;
        tiles.insert(part.clone(), tile);

        let global = globals[part.as_str()];
        let pivot = [
            snap_axis(f32::from(w) * 0.5 + global[0], w),
            snap_axis(f32::from(h) * 0.5 - global[2], h),
        ];
        layers.push(LayerSource {
            part: part.clone(),
            pivot,
            anchors: BTreeMap::new(),
            frames: vec![part.clone()],
            keys: BTreeMap::new(),
            sampling: LayerSampling::Nearest,
            mask: None,
            mask_only: false,
        });
        sources.push(SourceLayer {
            part: part.clone(),
            input_index: *input_index,
            origin,
            samples: pixels.iter().map(|&(xy, _)| xy).collect(),
        });
    }

    doc.representations.insert(
        "front".into(),
        Representation::Pixels(PixelArt {
            canvas: [w, h],
            palette: BTreeMap::new(),
            layers: Vec::new(),
            live: Some(LiveArt { tiles, layers }),
            world_height: None,
            observed: None,
        }),
    );
    doc.validate()?;
    Ok(sources)
}

fn global_offsets(doc: &Document) -> Result<BTreeMap<String, [f32; 3]>, String> {
    let Some(Representation::Surface(model)) = doc.representations.get("dots") else {
        return Err("missing dots surface representation".into());
    };
    let mut globals = BTreeMap::<String, [f32; 3]>::new();
    for id in doc.part_order()? {
        let node = model
            .nodes
            .get(id)
            .ok_or_else(|| format!("{id}: missing surface node"))?;
        let parent = doc.parts[id]
            .parent
            .as_deref()
            .map_or([0.0; 3], |p| globals[p]);
        globals.insert(
            id.to_owned(),
            std::array::from_fn(|i| parent[i] + node.offset[i]),
        );
    }
    Ok(globals)
}

fn snap_axis(v: f32, limit: u16) -> f32 {
    let max = f32::from(limit);
    if (-1e-4..0.0).contains(&v) {
        0.0
    } else if (max..=max + 1e-4).contains(&v) {
        max
    } else {
        v
    }
}
