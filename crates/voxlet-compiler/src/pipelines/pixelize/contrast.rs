//! PixelOE-inspired (Apache-2.0 algorithm) contrast-aware outline expansion and downscaling.

use image::{imageops::FilterType, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use super::quantize::{quantize_rgba_oklab, quantize_rgba_to_palette};

/// Downscaling filter strategy for converting illustrations or high-res sprites into pixel art.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelDownscaleMode {
    #[default]
    Contrast,
    Lanczos,
    Nearest,
    Center,
}

/// Configuration for contrast-aware pixelization and optional Oklab palette quantization.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PixelizeConfig {
    pub target_height: Option<u32>,
    pub mode: PixelDownscaleMode,
    pub outline_expand: f32,
    pub palette_colors: Option<u16>,
    pub dither_strength: f32,
    pub bg_tolerance: f32,
    /// Optional fixed sRGB palette (e.g. extracted from a canonical anchor image via `--palette-ref`)
    /// so every frame and action snaps to the exact same perceptual color set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_palette: Option<Vec<[u8; 3]>>,
}

impl Default for PixelizeConfig {
    fn default() -> Self {
        Self {
            target_height: None,
            mode: PixelDownscaleMode::Contrast,
            outline_expand: 0.65,
            palette_colors: None,
            dither_strength: 0.25,
            bg_tolerance: 38.0,
            fixed_palette: None,
        }
    }
}

#[inline]
fn luminance(rgb: [u8; 3]) -> f32 {
    0.299 * rgb[0] as f32 + 0.587 * rgb[1] as f32 + 0.114 * rgb[2] as f32
}

/// Resizes an RGBA image in premultiplied-alpha space with Lanczos3 filtering,
/// binarizes alpha at 128, and un-premultiplies surviving RGB pixels to avoid dark halos.
fn premultiplied_lanczos_resize(src: &RgbaImage, out_w: u32, out_h: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let mut premul = RgbaImage::new(sw, sh);
    for (dst, p) in premul.pixels_mut().zip(src.pixels()) {
        let a = p[3] as f32 / 255.0;
        *dst = Rgba([
            (p[0] as f32 * a).round().clamp(0.0, 255.0) as u8,
            (p[1] as f32 * a).round().clamp(0.0, 255.0) as u8,
            (p[2] as f32 * a).round().clamp(0.0, 255.0) as u8,
            p[3],
        ]);
    }
    let mut resized = image::imageops::resize(&premul, out_w, out_h, FilterType::Lanczos3);
    for p in resized.pixels_mut() {
        if p[3] < 128 {
            *p = Rgba([0, 0, 0, 0]);
        } else {
            let a = p[3] as f32 / 255.0;
            *p = Rgba([
                (p[0] as f32 / a).round().clamp(0.0, 255.0) as u8,
                (p[1] as f32 / a).round().clamp(0.0, 255.0) as u8,
                (p[2] as f32 / a).round().clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    }
    resized
}

/// Selectively strengthens dark outlines (erosion) and bright specular highlights (dilation)
/// over opaque pixels (`alpha >= 128`) using a 3×3 neighborhood luminance contrast weight map.
/// Transparent air pixels are never modified or bled into.
pub fn expand_outlines_contrast_aware(img: &RgbaImage, strength: f32) -> RgbaImage {
    let s = strength.clamp(0.0, 1.0);
    let (w, h) = img.dimensions();
    if s <= 0.0 || w == 0 || h == 0 {
        return img.clone();
    }

    let total = (w * h) as usize;
    let mut lums = vec![0.0f32; total];
    let mut opaque = vec![false; total];
    for (idx, p) in img.pixels().enumerate() {
        if p[3] >= 128 {
            opaque[idx] = true;
            lums[idx] = luminance([p[0], p[1], p[2]]);
        }
    }

    let mut out = img.clone();
    let mut neigh_lums = [0.0f32; 9];

    for y in 0..h {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for x in 0..w {
            let idx = (y * w + x) as usize;
            if !opaque[idx] {
                continue;
            }
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);

            let mut n = 0usize;
            let mut l_min = f32::INFINITY;
            let mut l_max = f32::NEG_INFINITY;
            let mut min_rgb = [0u8; 3];
            let mut max_rgb = [0u8; 3];

            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let ni = (ny * w + nx) as usize;
                    if !opaque[ni] {
                        continue;
                    }
                    let nl = lums[ni];
                    let np = img.get_pixel(nx, ny);
                    neigh_lums[n] = nl;
                    n += 1;
                    if nl < l_min {
                        l_min = nl;
                        min_rgb = [np[0], np[1], np[2]];
                    }
                    if nl > l_max {
                        l_max = nl;
                        max_rgb = [np[0], np[1], np[2]];
                    }
                }
            }

            if n <= 1 {
                continue;
            }
            let range = l_max - l_min;
            if range < 6.0 {
                continue;
            }

            let slice = &mut neigh_lums[..n];
            slice.sort_by(|a, b| a.total_cmp(b));
            let l_med = slice[n / 2];

            let contrast_low = (l_med - l_min).max(0.0);
            let contrast_high = (l_max - l_med).max(0.0);
            let denom = contrast_low + contrast_high + 1e-4;
            let range_weight = (range / 96.0).clamp(0.0, 1.0);

            let (target_rgb, blend_t) = if contrast_low >= contrast_high {
                let edge_w = (contrast_low / denom) * range_weight;
                (min_rgb, (s * edge_w).clamp(0.0, 1.0))
            } else {
                let edge_w = (contrast_high / denom) * range_weight;
                (max_rgb, (s * edge_w).clamp(0.0, 1.0))
            };

            let cur = *img.get_pixel(x, y);
            let inv = 1.0 - blend_t;
            out.put_pixel(
                x,
                y,
                Rgba([
                    (cur[0] as f32 * inv + target_rgb[0] as f32 * blend_t)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (cur[1] as f32 * inv + target_rgb[1] as f32 * blend_t)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (cur[2] as f32 * inv + target_rgb[2] as f32 * blend_t)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    cur[3],
                ]),
            );
        }
    }

    out
}

fn downsample_contrast_aware(src: &RgbaImage, out_w: u32, out_h: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let mut out = RgbaImage::new(out_w, out_h);
    let mut samples: Vec<([u8; 3], f32)> = Vec::new();
    let mut cell_lums: Vec<f32> = Vec::new();

    for oy in 0..out_h {
        let y0 = (((oy as f32 * sh as f32) / out_h as f32).floor() as u32).min(sh - 1);
        let y1 = ((((oy + 1) as f32 * sh as f32) / out_h as f32).ceil() as u32)
            .max(y0 + 1)
            .min(sh);
        for ox in 0..out_w {
            let x0 = (((ox as f32 * sw as f32) / out_w as f32).floor() as u32).min(sw - 1);
            let x1 = ((((ox + 1) as f32 * sw as f32) / out_w as f32).ceil() as u32)
                .max(x0 + 1)
                .min(sw);

            samples.clear();
            cell_lums.clear();
            let mut total = 0usize;

            for sy in y0..y1 {
                for sx in x0..x1 {
                    total += 1;
                    let p = src.get_pixel(sx, sy);
                    if p[3] >= 128 {
                        let rgb = [p[0], p[1], p[2]];
                        let l = luminance(rgb);
                        samples.push((rgb, l));
                        cell_lums.push(l);
                    }
                }
            }

            if samples.is_empty() || samples.len() * 2 < total {
                out.put_pixel(ox, oy, Rgba([0, 0, 0, 0]));
                continue;
            }

            cell_lums.sort_by(|a, b| a.total_cmp(b));
            let l_med = cell_lums[cell_lums.len() / 2];

            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_w = 0.0f32;
            for &(rgb, l) in &samples {
                let d = (l - l_med).abs() / 48.0;
                let w = 1.0 + d * d * 4.0;
                sum_r += rgb[0] as f32 * w;
                sum_g += rgb[1] as f32 * w;
                sum_b += rgb[2] as f32 * w;
                sum_w += w;
            }

            let inv_w = 1.0 / sum_w.max(1e-6);
            out.put_pixel(
                ox,
                oy,
                Rgba([
                    (sum_r * inv_w).round().clamp(0.0, 255.0) as u8,
                    (sum_g * inv_w).round().clamp(0.0, 255.0) as u8,
                    (sum_b * inv_w).round().clamp(0.0, 255.0) as u8,
                    255,
                ]),
            );
        }
    }

    out
}

fn downsample_nearest(src: &RgbaImage, out_w: u32, out_h: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let mut out = RgbaImage::new(out_w, out_h);
    for oy in 0..out_h {
        let sy = ((oy as u64 * sh as u64) / out_h as u64).min(sh as u64 - 1) as u32;
        for ox in 0..out_w {
            let sx = ((ox as u64 * sw as u64) / out_w as u64).min(sw as u64 - 1) as u32;
            let p = *src.get_pixel(sx, sy);
            if p[3] >= 128 {
                out.put_pixel(ox, oy, Rgba([p[0], p[1], p[2], 255]));
            } else {
                out.put_pixel(ox, oy, Rgba([0, 0, 0, 0]));
            }
        }
    }
    out
}

fn downsample_center(src: &RgbaImage, out_w: u32, out_h: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let mut out = RgbaImage::new(out_w, out_h);
    for oy in 0..out_h {
        let sy = (((oy as f32 + 0.5) * sh as f32) / out_h as f32)
            .floor()
            .clamp(0.0, (sh - 1) as f32) as u32;
        for ox in 0..out_w {
            let sx = (((ox as f32 + 0.5) * sw as f32) / out_w as f32)
                .floor()
                .clamp(0.0, (sw - 1) as f32) as u32;
            let p = *src.get_pixel(sx, sy);
            if p[3] >= 128 {
                out.put_pixel(ox, oy, Rgba([p[0], p[1], p[2], 255]));
            } else {
                out.put_pixel(ox, oy, Rgba([0, 0, 0, 0]));
            }
        }
    }
    out
}

/// Converts an RGBA image to crisp pixel art according to `config`.
/// Downscales only when `config.target_height` is `Some(h)` strictly smaller than `img.height()`.
/// Optionally applies Oklab palette quantization when `config.palette_colors` is `Some(k)` (`k >= 2`).
pub fn pixelize_rgba_image(img: &RgbaImage, config: &PixelizeConfig) -> RgbaImage {
    let (sw, sh) = img.dimensions();
    if sw == 0 || sh == 0 {
        return img.clone();
    }

    let (out_w, out_h, should_downscale) = match config.target_height {
        Some(h) => {
            let target_h = h.max(8);
            if target_h < sh {
                let target_w = ((sw as f32 * target_h as f32) / sh as f32)
                    .round()
                    .max(1.0) as u32;
                (target_w, target_h, true)
            } else {
                (sw, sh, false)
            }
        }
        None => (sw, sh, false),
    };

    let mut out = if should_downscale {
        match config.mode {
            PixelDownscaleMode::Contrast => {
                if config.outline_expand > 0.01 {
                    let expanded = expand_outlines_contrast_aware(img, config.outline_expand);
                    downsample_contrast_aware(&expanded, out_w, out_h)
                } else {
                    downsample_contrast_aware(img, out_w, out_h)
                }
            }
            PixelDownscaleMode::Lanczos => premultiplied_lanczos_resize(img, out_w, out_h),
            PixelDownscaleMode::Nearest => downsample_nearest(img, out_w, out_h),
            PixelDownscaleMode::Center => downsample_center(img, out_w, out_h),
        }
    } else {
        img.clone()
    };

    if let Some(palette) = config.fixed_palette.as_deref().filter(|p| !p.is_empty()) {
        quantize_rgba_to_palette(&mut out, palette, config.dither_strength);
    } else if let Some(k) = config.palette_colors {
        if k >= 2 {
            quantize_rgba_oklab(&mut out, k as usize, config.dither_strength);
        }
    }

    out
}
