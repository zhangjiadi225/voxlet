//! Reference CPU sampling and displacement grid evaluation for particle rigs.

use super::*;

impl Actor {
    /// Sample the rendered straight RGBA8 pixel at screen coordinate `xy`.
    pub fn sample(&self, xy: [u32; 2]) -> Result<[u8; 4], String> {
        let [w, h] = self.rig().size();
        if xy[0] >= w || xy[1] >= h {
            return Err(format!(
                "sample coordinate ({}, {}) out of bounds for {}x{} canvas",
                xy[0], xy[1], w, h
            ));
        }

        let disp = self.outer_at([xy[0] as f32, xy[1] as f32]);
        let sx = xy[0] as f64 + disp[0] as f64;
        let sy = xy[1] as f64 + disp[1] as f64;

        Ok(sample_bilinear_rgba(w, h, sx, sy, |qx, qy| {
            self.intermediate_texel(qx, qy)
        }))
    }

    /// Evaluate the outer (global) inverse displacement grid at global point `p`.
    pub(super) fn outer_at(&self, p: [f32; 2]) -> [f32; 2] {
        let [w, h] = self.rig().size();
        let step = self.rig().step();
        let (nx, ny) = grid_dims(w, h, step);
        if nx == 0 || ny == 0 || !p[0].is_finite() || !p[1].is_finite() {
            return [0.0, 0.0];
        }
        let step_f = step as f32;
        sample_grid(self.outer(), nx, ny, p[0] / step_f, p[1] / step_f)
    }

    /// Evaluate the inner (local) inverse displacement grid at global point `p`.
    /// Returns zero displacement outside the local region.
    pub(super) fn inner_at(&self, p: [f32; 2]) -> [f32; 2] {
        let [lx, ly, lw, lh] = self.rig().local();
        let step = self.rig().step();
        let (nx, ny) = grid_dims(lw, lh, step);
        if nx == 0 || ny == 0 || !p[0].is_finite() || !p[1].is_finite() {
            return [0.0, 0.0];
        }
        let rx = p[0] - lx as f32;
        let ry = p[1] - ly as f32;
        if rx < 0.0 || ry < 0.0 || rx >= lw as f32 || ry >= lh as f32 {
            return [0.0, 0.0];
        }
        let step_f = step as f32;
        sample_grid(self.inner(), nx, ny, rx / step_f, ry / step_f)
    }

    fn intermediate_texel(&self, qx: u32, qy: u32) -> [u8; 4] {
        let [w, h] = self.rig().size();
        let rgba = self.rgba();
        let disp = self.inner_at([qx as f32, qy as f32]);
        let sx = qx as f64 + disp[0] as f64;
        let sy = qy as f64 + disp[1] as f64;
        let src = sample_bilinear_rgba(w, h, sx, sy, |x, y| read_rgba(rgba, w, x, y));

        // Skip color overlay on transparent source texels to preserve alpha and hidden RGB.
        if src[3] == 0 {
            return src;
        }

        let [lx, ly, lw, lh] = self.rig().local();
        if lw == 0 || lh == 0 {
            return src;
        }
        if qx < lx || qy < ly || qx >= lx.saturating_add(lw) || qy >= ly.saturating_add(lh) {
            return src;
        }

        let idx = (qy - ly) as usize * lw as usize + (qx - lx) as usize;
        let Some(&[ir, ig, ib, ia]) = self.ink().get(idx) else {
            return src;
        };
        if !ia.is_finite() || (ia <= 0.0 && ir == 0.0 && ig == 0.0 && ib == 0.0) {
            return src;
        }

        let inv_a = 1.0 - ia.clamp(0.0, 1.0);
        [
            round_u8(ir + src[0] as f32 * inv_a),
            round_u8(ig + src[1] as f32 * inv_a),
            round_u8(ib + src[2] as f32 * inv_a),
            src[3],
        ]
    }
}

#[inline]
fn grid_dims(width: u32, height: u32, step: u32) -> (usize, usize) {
    if width == 0 || height == 0 || step == 0 {
        return (0, 0);
    }
    let nx = (width - 1).div_ceil(step) as usize + 1;
    let ny = (height - 1).div_ceil(step) as usize + 1;
    (nx, ny)
}

fn sample_grid(grid: &[[f32; 2]], nx: usize, ny: usize, u: f32, v: f32) -> [f32; 2] {
    if nx == 0 || ny == 0 || !u.is_finite() || !v.is_finite() {
        return [0.0, 0.0];
    }
    let Some(expected) = nx.checked_mul(ny) else {
        return [0.0, 0.0];
    };
    if grid.len() < expected {
        return [0.0, 0.0];
    }

    let max_x = (nx - 1) as f32;
    let max_y = (ny - 1) as f32;
    let cu = u.clamp(0.0, max_x);
    let cv = v.clamp(0.0, max_y);

    let x0 = (cu.floor() as usize).min(nx - 1);
    let y0 = (cv.floor() as usize).min(ny - 1);
    let x1 = (x0 + 1).min(nx - 1);
    let y1 = (y0 + 1).min(ny - 1);
    let fx = cu - x0 as f32;
    let fy = cv - y0 as f32;

    let d00 = grid[y0 * nx + x0];
    let d10 = grid[y0 * nx + x1];
    let d01 = grid[y1 * nx + x0];
    let d11 = grid[y1 * nx + x1];

    let wx0 = 1.0 - fx;
    let wy0 = 1.0 - fy;
    let w00 = wx0 * wy0;
    let w10 = fx * wy0;
    let w01 = wx0 * fy;
    let w11 = fx * fy;

    [
        d00[0] * w00 + d10[0] * w10 + d01[0] * w01 + d11[0] * w11,
        d00[1] * w00 + d10[1] * w10 + d01[1] * w01 + d11[1] * w11,
    ]
}

#[inline]
fn read_rgba(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let base = (y as usize)
        .saturating_mul(w as usize)
        .saturating_add(x as usize)
        .saturating_mul(4);
    if base.saturating_add(4) <= rgba.len() {
        [rgba[base], rgba[base + 1], rgba[base + 2], rgba[base + 3]]
    } else {
        [0, 0, 0, 0]
    }
}

#[inline]
fn round_u8(v: f32) -> u8 {
    v.round_ties_even().clamp(0.0, 255.0) as u8
}

/// Premultiplied-alpha bilinear sampling matching `ref/sampler.py`.
///
/// Exact integer coordinates pass through untouched (preserving hidden RGB on
/// alpha-0 texels). Fractional coordinates interpolate in premultiplied byte-sRGB
/// space with transparent out-of-bounds borders and round-to-nearest-even after
/// unpremultiplication.
fn sample_bilinear_rgba<F>(w: u32, h: u32, sx: f64, sy: f64, mut fetch: F) -> [u8; 4]
where
    F: FnMut(u32, u32) -> [u8; 4],
{
    if w == 0 || h == 0 || !sx.is_finite() || !sy.is_finite() {
        return [0, 0, 0, 0];
    }
    if sx <= -1.0 || sy <= -1.0 || sx >= w as f64 || sy >= h as f64 {
        return [0, 0, 0, 0];
    }

    let ix0 = sx.floor() as i64;
    let iy0 = sy.floor() as i64;
    let fx_f64 = sx - ix0 as f64;
    let fy_f64 = sy - iy0 as f64;
    let wi = w as i64;
    let hi = h as i64;

    if fx_f64 == 0.0 && fy_f64 == 0.0 {
        if ix0 >= 0 && ix0 < wi && iy0 >= 0 && iy0 < hi {
            return fetch(ix0 as u32, iy0 as u32);
        }
        return [0, 0, 0, 0];
    }

    let fx = fx_f64 as f32;
    let fy = fy_f64 as f32;
    let omx = 1.0 - fx;
    let omy = 1.0 - fy;
    let ix1 = ix0 + 1;
    let iy1 = iy0 + 1;

    let corners = [
        (ix0, iy0, omx * omy),
        (ix1, iy0, fx * omy),
        (ix0, iy1, omx * fy),
        (ix1, iy1, fx * fy),
    ];

    let mut a_acc = 0.0_f32;
    let mut rgb_acc = [0.0_f32; 3];

    for (cx, cy, weight) in corners {
        if weight == 0.0 || cx < 0 || cx >= wi || cy < 0 || cy >= hi {
            continue;
        }
        let pix = fetch(cx as u32, cy as u32);
        let wa = weight * pix[3] as f32;
        a_acc += wa;
        rgb_acc[0] += wa * pix[0] as f32;
        rgb_acc[1] += wa * pix[1] as f32;
        rgb_acc[2] += wa * pix[2] as f32;
    }

    let a_u8 = round_u8(a_acc);
    if a_u8 == 0 || a_acc <= 0.0 {
        return [0, 0, 0, 0];
    }

    [
        round_u8(rgb_acc[0] / a_acc),
        round_u8(rgb_acc[1] / a_acc),
        round_u8(rgb_acc[2] / a_acc),
        a_u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_integer_tap_preserves_hidden_rgb() {
        let rgba = [120, 80, 40, 0, 200, 100, 50, 255];
        let got = sample_bilinear_rgba(2, 1, 0.0, 0.0, |x, y| read_rgba(&rgba, 2, x, y));
        assert_eq!(got, [120, 80, 40, 0]);
    }

    #[test]
    fn fractional_transparent_zeroes_rgb() {
        let rgba = [120, 80, 40, 0, 200, 100, 50, 0];
        let got = sample_bilinear_rgba(2, 1, 0.5, 0.0, |x, y| read_rgba(&rgba, 2, x, y));
        assert_eq!(got, [0, 0, 0, 0]);
    }

    #[test]
    fn top_edge_and_last_pixel_fade_without_fringing() {
        let rgba = [200, 100, 50, 200, 80, 160, 240, 100];
        // Half a pixel above top edge (row 0): blends with transparent border.
        let top = sample_bilinear_rgba(2, 1, 0.0, -0.5, |x, y| read_rgba(&rgba, 2, x, y));
        assert_eq!(top, [200, 100, 50, 100]);

        // Past the last pixel (x = 1.25): 0.75 weight on pixel 1, 0.25 on transparent border.
        let right = sample_bilinear_rgba(2, 1, 1.25, 0.0, |x, y| read_rgba(&rgba, 2, x, y));
        assert_eq!(right, [80, 160, 240, 75]);

        // At and beyond exact out-of-bounds boundaries.
        assert_eq!(
            sample_bilinear_rgba(2, 1, 0.0, -1.0, |x, y| read_rgba(&rgba, 2, x, y)),
            [0, 0, 0, 0]
        );
        assert_eq!(
            sample_bilinear_rgba(2, 1, 2.0, 0.0, |x, y| read_rgba(&rgba, 2, x, y)),
            [0, 0, 0, 0]
        );
    }

    #[test]
    fn round_nearest_even_behavior() {
        assert_eq!(round_u8(0.5), 0);
        assert_eq!(round_u8(1.5), 2);
        assert_eq!(round_u8(2.5), 2);
        assert_eq!(round_u8(255.6), 255);
        assert_eq!(round_u8(-1.0), 0);
    }

    #[test]
    fn sample_grid_clamps_and_guards_bounds() {
        let grid = [[0.0, 0.0], [2.0, 0.0], [0.0, 4.0], [2.0, 4.0]];
        assert_eq!(sample_grid(&grid, 2, 2, 0.5, 0.5), [1.0, 2.0]);
        assert_eq!(sample_grid(&grid, 2, 2, -0.25, 0.5), [0.0, 2.0]);
        assert_eq!(sample_grid(&grid, 2, 2, 1.5, 1.5), [2.0, 4.0]);
        assert_eq!(sample_grid(&grid, 2, 2, f32::NAN, 0.0), [0.0, 0.0]);
        assert_eq!(sample_grid(&[], 2, 2, 0.0, 0.0), [0.0, 0.0]);
    }
}
