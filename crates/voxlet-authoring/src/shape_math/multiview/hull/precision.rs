//! Bound final f32 station positions without assuming a particular ring density.
use super::{Span, Strip};
use glam::DVec2;

pub(super) const ROW_TOLERANCE_PX: f64 = 0.50001;

pub(super) fn row_check(strips: &[Strip<'_>], z: f64) -> (f64, bool) {
    let mut maximum = 0.0_f64;
    let mut on_canvas = true;
    for strip in strips {
        let camera = strip.camera;
        let v = (f64::from(z as f32) * camera.down.z - camera.origin.y) * camera.scale;
        on_canvas &= (0.0..=camera.size.y).contains(&v);
        maximum = maximum.max((v - strip.row.v_px).abs());
    }
    (maximum, on_canvas && maximum <= ROW_TOLERANCE_PX)
}

pub(super) struct Bounds {
    low: DVec2,
    high: DVec2,
    error: DVec2,
}

impl Bounds {
    pub(super) fn new(low: DVec2, high: DVec2) -> Option<Self> {
        // Rounding is monotone. For axial cameras the rounded box alone
        // suffices, even if a distant center has a large absolute ULP.
        let min = low.as_vec2();
        let max = high.as_vec2();
        if !min.is_finite() || !max.is_finite() || !min.cmplt(max).all() {
            return None;
        }
        // For oblique cameras a box loses the x/y correlation. Intersect
        // its projection with the original support plus the worst possible
        // dot-product change from nearest rounding in each coordinate.
        let limit = low.abs().max(high.abs());
        let error = limit * (0.5 * f64::from(f32::EPSILON))
            + DVec2::splat(0.5 * f64::from(f32::from_bits(1)));
        Some(Self {
            low: min.as_dvec2(),
            high: max.as_dvec2(),
            error,
        })
    }

    pub(super) fn span(&self, dir: DVec2, [lo, hi]: Span) -> Span {
        let a = dir * self.low;
        let b = dir * self.high;
        let delta = dir.abs().dot(self.error);
        let min = a.min(b);
        let max = a.max(b);
        [
            (lo - delta).max(min.x + min.y),
            (hi + delta).min(max.x + max.y),
        ]
    }
}
