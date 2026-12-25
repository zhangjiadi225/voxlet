//! Clean-room Sobel / heightfield tangent-space normal-map generator for 2D/2.5D sprites.

use image::{Rgba, RgbaImage};

const BEVEL_RADIUS: i32 = 3;

#[inline]
fn luminance(p: &Rgba<u8>) -> f32 {
    (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0
}

/// Computes normalized distance `[0.0, 1.0]` to the nearest transparent pixel (`alpha < 16`)
/// within `BEVEL_RADIUS` (clamped to image bounds so solid edge-to-edge images stay flat).
fn soft_alpha_bevel(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> f32 {
    let max_dist_sq = (BEVEL_RADIUS * BEVEL_RADIUS) as f32;
    let mut min_dist_sq = max_dist_sq;
    let x0 = x.saturating_sub(BEVEL_RADIUS as u32);
    let y0 = y.saturating_sub(BEVEL_RADIUS as u32);
    let x1 = (x + BEVEL_RADIUS as u32).min(w - 1);
    let y1 = (y + BEVEL_RADIUS as u32).min(h - 1);

    for ny in y0..=y1 {
        let dy = ny as i32 - y as i32;
        for nx in x0..=x1 {
            if img.get_pixel(nx, ny)[3] < 16 {
                let dx = nx as i32 - x as i32;
                let d2 = (dx * dx + dy * dy) as f32;
                if d2 < min_dist_sq {
                    min_dist_sq = d2;
                    if d2 <= 1.0 {
                        return (1.0 / BEVEL_RADIUS as f32).clamp(0.0, 1.0);
                    }
                }
            }
        }
    }
    (min_dist_sq.sqrt() / BEVEL_RADIUS as f32).clamp(0.0, 1.0)
}

/// Generates a tangent-space RGBA8 normal map from an RGBA sprite using luminance height
/// blended with a soft alpha bevel and 3×3 Sobel gradients.
///
/// - `strength` is clamped to `[0.1, 8.0]`.
/// - Output follows OpenGL tangent-space convention (`+X` right, `+Y` up, `+Z` out).
/// - Fully transparent pixels (`alpha == 0`) keep neutral `[128, 128, 255, 0]`.
pub fn generate_sprite_normal_map(img: &RgbaImage, strength: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return RgbaImage::new(w, h);
    }

    let gain = strength.clamp(0.1, 8.0) * 0.5;
    let mut height = vec![0.0f32; (w as usize) * (h as usize)];

    for y in 0..h {
        let row = (y as usize) * (w as usize);
        for x in 0..w {
            let p = img.get_pixel(x, y);
            if p[3] == 0 {
                continue;
            }
            let a_norm = p[3] as f32 / 255.0;
            let lum = luminance(p);
            let bevel = soft_alpha_bevel(img, x, y, w, h);
            height[row + x as usize] = (0.45 * lum + 0.55 * bevel) * a_norm;
        }
    }

    let sample_h = |sx: u32, sy: u32| -> f32 {
        let cx = sx.min(w - 1) as usize;
        let cy = sy.min(h - 1) as usize;
        height[cy * (w as usize) + cx]
    };

    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let a = img.get_pixel(x, y)[3];
            if a == 0 {
                out.put_pixel(x, y, Rgba([128, 128, 255, 0]));
                continue;
            }
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);

            let tl = sample_h(xm, ym);
            let tc = sample_h(x, ym);
            let tr = sample_h(xp, ym);
            let ml = sample_h(xm, y);
            let mr = sample_h(xp, y);
            let bl = sample_h(xm, yp);
            let bc = sample_h(x, yp);
            let br = sample_h(xp, yp);

            let dx = (tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl);
            let dy = (bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr);

            let nx = -dx * gain;
            let ny = dy * gain;
            let nz = 1.0f32;
            let inv_len = (nx * nx + ny * ny + nz * nz).sqrt().recip();

            let r = ((nx * inv_len * 0.5 + 0.5) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = ((ny * inv_len * 0.5 + 0.5) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = ((nz * inv_len * 0.5 + 0.5) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            out.put_pixel(x, y, Rgba([r, g, b, a]));
        }
    }

    out
}
