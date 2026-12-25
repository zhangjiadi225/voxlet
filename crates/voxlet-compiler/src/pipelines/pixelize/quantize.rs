//! Pure-Rust Oklab color-space conversion and palette quantization with optional Bayer 4×4 dithering.

use std::collections::HashMap;

use image::RgbaImage;

/// 4×4 ordered Bayer threshold matrix normalized to `(-0.5, 0.5)`.
const BAYER_4X4: [[f32; 4]; 4] = [
    [-0.46875, 0.03125, -0.34375, 0.15625],
    [0.28125, -0.21875, 0.40625, -0.09375],
    [-0.28125, 0.21875, -0.40625, 0.09375],
    [0.46875, -0.03125, 0.34375, -0.15625],
];

#[inline]
fn srgb_u8_to_linear(c: u8) -> f32 {
    let s = c as f32 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb_u8(c: f32) -> u8 {
    let clamped = c.clamp(0.0, 1.0);
    let s = if clamped <= 0.0031308 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Converts an sRGB triplet (`[0..=255]`) into Björn Ottosson's perceptual Oklab space `[L, a, b]`.
pub fn srgb_to_oklab(rgb: [u8; 3]) -> [f32; 3] {
    let r = srgb_u8_to_linear(rgb[0]);
    let g = srgb_u8_to_linear(rgb[1]);
    let b = srgb_u8_to_linear(rgb[2]);

    let l = 0.412_221_5 * r + 0.536_332_5 * g + 0.051_446 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_397 * b;
    let s = 0.088_302_5 * r + 0.281_718_8 * g + 0.629_978_7 * b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    [
        0.210_454_3 * l_ + 0.793_617_8 * m_ - 0.004_072 * s_,
        1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        0.025_904 * l_ + 0.782_771_8 * m_ - 0.808_675_8 * s_,
    ]
}

/// Converts an Oklab triplet `[L, a, b]` back into clamped sRGB (`[0..=255]`).
pub fn oklab_to_srgb(lab: [f32; 3]) -> [u8; 3] {
    let l_ = lab[0] + 0.396_337_8 * lab[1] + 0.215_803_8 * lab[2];
    let m_ = lab[0] - 0.105_561_3 * lab[1] - 0.063_854_2 * lab[2];
    let s_ = lab[0] - 0.089_484_2 * lab[1] - 1.291_485_5 * lab[2];

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_9 * s;
    let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s;
    let b = -0.004_196_1 * l - 0.703_418_6 * m + 1.707_614_7 * s;

    [
        linear_to_srgb_u8(r),
        linear_to_srgb_u8(g),
        linear_to_srgb_u8(b),
    ]
}

#[derive(Clone, Copy)]
struct ColorSample {
    lab: [f32; 3],
    count: usize,
}

#[inline]
fn lab_dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

fn box_widest_axis_and_score(samples: &[ColorSample]) -> (usize, f32) {
    let mut mins = [f32::INFINITY; 3];
    let mut maxs = [f32::NEG_INFINITY; 3];
    let mut total_count = 0usize;
    for s in samples {
        total_count += s.count;
        for c in 0..3 {
            mins[c] = mins[c].min(s.lab[c]);
            maxs[c] = maxs[c].max(s.lab[c]);
        }
    }
    let mut best_axis = 0usize;
    let mut best_range = -1.0f32;
    for c in 0..3 {
        let r = maxs[c] - mins[c];
        if r > best_range {
            best_range = r;
            best_axis = c;
        }
    }
    let weight = ((total_count as f32) + 1.0).log2().max(1.0);
    (best_axis, best_range.max(0.0) * weight)
}

fn weighted_centroid(samples: &[ColorSample]) -> [f32; 3] {
    let mut sum = [0.0f64; 3];
    let mut total = 0.0f64;
    for s in samples {
        let w = s.count as f64;
        sum[0] += s.lab[0] as f64 * w;
        sum[1] += s.lab[1] as f64 * w;
        sum[2] += s.lab[2] as f64 * w;
        total += w;
    }
    if total <= 0.0 {
        return [0.0, 0.0, 0.0];
    }
    [
        (sum[0] / total) as f32,
        (sum[1] / total) as f32,
        (sum[2] / total) as f32,
    ]
}

fn build_oklab_palette(samples: &[ColorSample], max_colors: usize) -> Vec<[u8; 3]> {
    let mut boxes: Vec<Vec<ColorSample>> = vec![samples.to_vec()];

    while boxes.len() < max_colors {
        let mut split_idx: Option<(usize, usize)> = None;
        let mut best_score = -1.0f32;

        for (i, b) in boxes.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            let (axis, score) = box_widest_axis_and_score(b);
            if score > best_score {
                best_score = score;
                split_idx = Some((i, axis));
            }
        }

        let Some((idx, axis)) = split_idx else {
            break;
        };

        let mut target = boxes.swap_remove(idx);
        target.sort_by(|a, b| a.lab[axis].total_cmp(&b.lab[axis]));

        let total_weight: usize = target.iter().map(|s| s.count).sum();
        let half = total_weight / 2;
        let mut acc = 0usize;
        let mut cut = 1usize;
        for (i, s) in target.iter().enumerate() {
            acc += s.count;
            if acc >= half {
                cut = (i + 1).clamp(1, target.len() - 1);
                break;
            }
        }

        let right = target.split_off(cut);
        boxes.push(target);
        boxes.push(right);
    }

    let mut centroids: Vec<[f32; 3]> = boxes.iter().map(|b| weighted_centroid(b)).collect();
    let k = centroids.len();
    if k == 0 {
        return Vec::new();
    }

    // 3 iterations of weighted k-means refinement in Oklab space.
    for _ in 0..3 {
        let mut sums = vec![[0.0f64; 3]; k];
        let mut weights = vec![0.0f64; k];
        for s in samples {
            let mut best_ci = 0usize;
            let mut best_d = f32::INFINITY;
            for (ci, c) in centroids.iter().enumerate() {
                let d = lab_dist_sq(s.lab, *c);
                if d < best_d {
                    best_d = d;
                    best_ci = ci;
                }
            }
            let w = s.count as f64;
            sums[best_ci][0] += s.lab[0] as f64 * w;
            sums[best_ci][1] += s.lab[1] as f64 * w;
            sums[best_ci][2] += s.lab[2] as f64 * w;
            weights[best_ci] += w;
        }
        for ci in 0..k {
            if weights[ci] > 0.0 {
                let w = weights[ci];
                centroids[ci] = [
                    (sums[ci][0] / w) as f32,
                    (sums[ci][1] / w) as f32,
                    (sums[ci][2] / w) as f32,
                ];
            }
        }
    }

    centroids.into_iter().map(oklab_to_srgb).collect()
}

/// Extracts up to `max_colors` representative sRGB colors from opaque pixels (`alpha >= 128`)
/// using perceptual Oklab median-cut + 3 weighted k-means refinement iterations.
pub fn extract_oklab_palette(img: &RgbaImage, max_colors: usize) -> Vec<[u8; 3]> {
    if max_colors < 2 || img.width() == 0 || img.height() == 0 {
        return Vec::new();
    }

    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    let mut opaque_total = 0usize;
    for p in img.pixels() {
        if p[3] >= 128 {
            opaque_total += 1;
            *counts.entry([p[0], p[1], p[2]]).or_insert(0) += 1;
        }
    }
    if opaque_total == 0 {
        return Vec::new();
    }
    if counts.len() <= max_colors {
        let mut colors: Vec<[u8; 3]> = counts.into_keys().collect();
        colors.sort_unstable();
        return colors;
    }

    let samples: Vec<ColorSample> = counts
        .into_iter()
        .map(|(rgb, count)| ColorSample {
            lab: srgb_to_oklab(rgb),
            count,
        })
        .collect();
    build_oklab_palette(&samples, max_colors)
}

/// Quantizes opaque pixels (`alpha >= 128`) in-place onto a caller-supplied `palette_rgb`
/// using nearest perceptual Oklab distance and optional Bayer 4×4 ordered dithering.
pub fn quantize_rgba_to_palette(
    img: &mut RgbaImage,
    palette_rgb: &[[u8; 3]],
    dither_strength: f32,
) {
    if palette_rgb.is_empty() || img.width() == 0 || img.height() == 0 {
        return;
    }
    let palette_lab: Vec<[f32; 3]> = palette_rgb.iter().copied().map(srgb_to_oklab).collect();

    let dither_amount = dither_strength.clamp(0.0, 1.0);
    let dither_spread = (0.5 / (palette_rgb.len() as f32).cbrt()).clamp(0.025, 0.12);
    let dither_scale = dither_amount * dither_spread;

    for (x, y, p) in img.enumerate_pixels_mut() {
        if p[3] < 128 {
            continue;
        }
        let mut lab = srgb_to_oklab([p[0], p[1], p[2]]);
        if dither_scale > 0.0 {
            let bias = BAYER_4X4[(y as usize) & 3][(x as usize) & 3] * dither_scale;
            lab[0] = (lab[0] + bias).clamp(0.0, 1.0);
        }

        let mut best_i = 0usize;
        let mut best_d = f32::INFINITY;
        for (i, c) in palette_lab.iter().enumerate() {
            let d = lab_dist_sq(lab, *c);
            if d < best_d {
                best_d = d;
                best_i = i;
            }
        }
        let q = palette_rgb[best_i];
        p[0] = q[0];
        p[1] = q[1];
        p[2] = q[2];
    }
}

/// Quantizes opaque pixels (`alpha >= 128`) in-place onto at most `max_colors` colors using
/// perceptual Oklab median-cut followed by 3 iterations of weighted k-means refinement and
/// optional Bayer 4×4 ordered dithering. Transparent pixels are left untouched.
pub fn quantize_rgba_oklab(img: &mut RgbaImage, max_colors: usize, dither_strength: f32) {
    if max_colors < 2 || img.width() == 0 || img.height() == 0 {
        return;
    }
    let palette_rgb = extract_oklab_palette(img, max_colors);
    if palette_rgb.is_empty() {
        return;
    }
    quantize_rgba_to_palette(img, &palette_rgb, dither_strength);
}
