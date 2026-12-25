use image::{imageops, GrayImage, Luma, Rgb, RgbImage, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::Path;
use voxlet_format::media::*;

use super::storage::*;

/// Reference pixel operation. The accumulator is linear premultiplied RGBA.
/// Stored PNG colors stay straight, even at a coverage of 1/255.
pub fn composite_linear(
    dst: [f32; 4],
    src: [u8; 4],
    space: ColorSpaceTag,
    opacity: f32,
    mode: BlendMode,
) -> [f32; 4] {
    let a = src[3] as f32 / 255.0 * opacity.clamp(0.0, 1.0);
    let mut out = [0.0; 4];
    for i in 0..3 {
        let c = src[i] as f32 / 255.0;
        let linear = match space {
            ColorSpaceTag::Srgb if c <= 0.04045 => c / 12.92,
            ColorSpaceTag::Srgb => ((c + 0.055) / 1.055).powf(2.4),
            ColorSpaceTag::Bt709 if c < 0.081 => c / 4.5,
            ColorSpaceTag::Bt709 => ((c + 0.099) / 1.099).powf(1.0 / 0.45),
        };
        let s = linear * a;
        out[i] = match mode {
            BlendMode::Over => s + dst[i] * (1.0 - a),
            BlendMode::Add => s + dst[i],
            BlendMode::Screen => s + dst[i] * (1.0 - s),
        };
    }
    out[3] = match mode {
        BlendMode::Add => (a + dst[3]).min(1.0),
        _ => a + dst[3] * (1.0 - a),
    };
    out
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorMode {
    #[default]
    Centroid,
    BottomCenter,
    TopLeft,
}

pub(crate) struct SampleInput<'a> {
    pub frame_id: u32,
    pub revision: Option<u32>,
    pub rgba: &'a RgbaImage,
    pub emission: Option<&'a RgbaImage>,
    pub confidence: f32,
    pub provenance: ProvenanceKind,
    pub visibility: Visibility,
    pub background: bool,
}

pub(crate) fn save_sample(
    root: &Path,
    prefix: &str,
    input: SampleInput<'_>,
    pad: u32,
    anchor: AnchorMode,
) -> io::Result<LayerSample> {
    let Some(rect) = tight_alpha_bbox_nonzero(input.rgba, pad) else {
        let mut empty = LayerSample::occluded(input.frame_id);
        empty.confidence = input.confidence;
        empty.provenance = input.provenance;
        return Ok(empty);
    };
    let (w, h) = (rect.width, rect.height);
    let mut rgb = RgbImage::new(w, h);
    let mut alpha = GrayImage::new(w, h);
    let mut weights = [0.0_f64; 3];
    for (x, y, p) in rgb.enumerate_pixels_mut() {
        let [r, g, b, a] = input.rgba.get_pixel(rect.x as u32 + x, rect.y as u32 + y).0;
        *p = Rgb([r, g, b]);
        alpha.put_pixel(x, y, Luma([a]));
        weights[0] += (x as f64 + 0.5) * a as f64;
        weights[1] += (y as f64 + 0.5) * a as f64;
        weights[2] += a as f64;
    }
    let anchor_px = match anchor {
        AnchorMode::TopLeft => [0.0, 0.0],
        AnchorMode::BottomCenter => [w as f32 * 0.5, h as f32],
        AnchorMode::Centroid => [
            (weights[0] / weights[2]) as f32,
            (weights[1] / weights[2]) as f32,
        ],
    };
    let version = input.revision.map(|r| format!("r{r}/")).unwrap_or_default();
    let path = |channel: &str| format!("{prefix}{channel}/{version}f_{:05}.png", input.frame_id);
    let color_path = path(if input.background {
        "background"
    } else {
        "color"
    });
    let alpha_path = path("alpha");
    save_rgb8(&local_path(root, &color_path)?, &rgb)?;
    save_alpha8(&local_path(root, &alpha_path)?, &alpha)?;
    let emission = if let Some(img) = input.emission {
        if img.dimensions() != input.rgba.dimensions() {
            return Err(invalid("emission size mismatch"));
        }
        let rel = path("emission");
        save_rgba8(
            &local_path(root, &rel)?,
            &imageops::crop_imm(img, rect.x as u32, rect.y as u32, w, h).to_image(),
        )?;
        Some(blob(rel, rect))
    } else {
        None
    };
    Ok(LayerSample {
        frame_id: input.frame_id,
        rect,
        anchor_px,
        color: Some(blob(color_path, rect)),
        alpha: Some(blob(alpha_path, rect)),
        emission,
        flow: None,
        depth: None,
        visibility: input.visibility,
        provenance: input.provenance,
        confidence: input.confidence,
    })
}

/// Use the first visible sample so an initial occlusion cannot blank the preview.
pub(crate) fn write_asset(dir: &Path, asset: &mut MediaAsset) -> io::Result<()> {
    let (sample, color) = asset
        .samples()
        .iter()
        .filter(|s| s.visibility != Visibility::Occluded)
        .find_map(|s| s.color.as_ref().map(|color| (s, color)))
        .ok_or_else(|| invalid("asset contains no visible samples"))?;
    let mut preview = load_rgba8(&local_path(dir, &color.rel_path)?)?;
    if let Some(a) = &sample.alpha {
        let alpha = load_alpha8(&local_path(dir, &a.rel_path)?)?;
        if preview.dimensions() != alpha.dimensions() {
            return Err(invalid("alpha size mismatch"));
        }
        for (pixel, mask) in preview.pixels_mut().zip(alpha.pixels()) {
            pixel[3] = mask[0];
        }
    }
    let mut counts = HashMap::<[u8; 3], u64>::new();
    for p in preview.pixels().filter(|p| p[3] != 0) {
        *counts.entry([p[0], p[1], p[2]]).or_default() += u64::from(p[3]);
    }
    let mut colors: Vec<_> = counts.into_iter().collect();
    let rank = |&(rgb, count): &([u8; 3], u64)| (std::cmp::Reverse(count), rgb);
    if colors.len() > 5 {
        colors.select_nth_unstable_by_key(5, rank);
        colors.truncate(5);
    }
    colors.sort_unstable_by_key(rank);
    asset.dominant_colors = colors.into_iter().map(|c| c.0).collect();
    save_rgba8(&dir.join(&asset.preview_rel_path), &preview)?;
    write_json(&dir.join("provenance.json"), &asset.provenance)?;
    write_json(&dir.join("asset.json"), asset)
}
