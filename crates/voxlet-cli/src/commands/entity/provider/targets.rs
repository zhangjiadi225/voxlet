//! Normalize explicit repair plans once. The importer and the provider see
//! identical known pixels. Only the importer owns the allowed write regions.
use super::plane;
use image::{GrayImage, RgbaImage};
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use voxlet_compiler::{
    media::storage,
    pipelines::image::{MaskChannel, Segment},
};

pub(super) fn prepare(
    base: &Path,
    dir: &Path,
    source: &RgbaImage,
    parts: &mut [Value],
    targets: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    if targets.is_empty() {
        return Err("inpainting requires at least one target mask".into());
    }
    for name in targets.keys() {
        if !parts.iter().any(|part| part["id"] == name.as_str()) {
            return Err(format!("unknown inpaint target {name}"));
        }
    }
    let (w, h) = source.dimensions();
    let load = |file: &str| {
        let path = plane(base, file, [w, h])?;
        storage::load_rgba8(Path::new(&path)).map_err(|e| e.to_string())
    };
    for (i, part) in parts.iter_mut().enumerate() {
        let mut entry = part.clone();
        let given_layer = part.get("image").is_some();
        if !given_layer {
            entry["image"] = json!("source.png");
        }
        let layer: Segment =
            serde_json::from_value(entry).map_err(|e| format!("invalid segment: {e}"))?;
        let id = &layer.id;
        let target = targets.get_mut(id);
        if layer.mask.is_none() && !given_layer && target.is_none() {
            return Err(format!("{id}: expected image, mask or target"));
        }
        let pixels;
        let ink = if given_layer {
            pixels = load(&layer.image)?;
            let name = format!("layer-{i}.png");
            storage::save_rgba8(&dir.join(&name), &pixels).map_err(|e| e.to_string())?;
            part["image"] = json!(name);
            &pixels
        } else {
            source
        };
        let mask = layer.mask.as_deref().map(load).transpose()?;
        let mut visible = GrayImage::new(w, h);
        for ((x, y, p), out) in ink.enumerate_pixels().zip(visible.pixels_mut()) {
            if p[3] != 0
                && mask
                    .as_ref()
                    .is_none_or(|m| layer.channel.selected(m.get_pixel(x, y)))
            {
                out[0] = 255;
            }
        }
        if let Some(file) = target {
            let input = load(file)?;
            let mut region = GrayImage::new(w, h);
            let mut requested = false;
            for ((x, y, p), out) in input.enumerate_pixels().zip(region.pixels_mut()) {
                if MaskChannel::Luma.selected(p) {
                    let known = visible.get_pixel_mut(x, y);
                    // A target alone denotes a hole in the flattened source.
                    // Explicit visible masks and existing layer pixels always win.
                    if known[0] != 0 && (mask.is_some() || given_layer) {
                        return Err(format!("{id}: target overlaps known pixel at ({x}, {y})"));
                    }
                    known[0] = 0;
                    out[0] = 255;
                    requested = true;
                }
            }
            if !requested {
                return Err(format!("{id}: empty target mask"));
            }
            *file = format!("target-{i}.png");
            storage::save_alpha8(&dir.join(file), &region).map_err(|e| e.to_string())?;
        }
        let name = format!("known-{i}.png");
        storage::save_alpha8(&dir.join(&name), &visible).map_err(|e| e.to_string())?;
        part["mask"] = json!(name);
        part["channel"] = json!("luma");
    }
    Ok(())
}

#[derive(Serialize)]
pub(super) struct Counts {
    requested: usize,
    applied: usize,
    discarded: usize,
}

/// Accept isolated fills or a complete processed image. Only requested
/// nontransparent pixels become inferred samples. Discard the rest.
pub(super) fn restrict(mask: &Path, fill: &Path, output: &Path) -> Result<Counts, String> {
    let target = storage::load_alpha8(mask).map_err(|e| e.to_string())?;
    let mut result = storage::load_rgba8(fill).map_err(|e| e.to_string())?;
    let mut counts = Counts {
        requested: 0,
        applied: 0,
        discarded: 0,
    };
    for (p, m) in result.pixels_mut().zip(target.pixels()) {
        if m[0] != 0 {
            counts.requested += 1;
            counts.applied += usize::from(p[3] != 0);
        } else {
            counts.discarded += usize::from(p[3] != 0);
            p.0 = [0; 4];
        }
    }
    if counts.applied == 0 {
        return Err("no nontransparent fill pixels inside the target".into());
    }
    storage::save_rgba8(output, &result).map_err(|e| e.to_string())?;
    Ok(counts)
}
