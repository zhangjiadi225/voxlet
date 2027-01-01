//! Minimize the length of a rest edge plus two independent affine offsets.
//! An adjacent pair of scalar inputs has no attainable interior. Its ends
//! remain separate even if one is a weight activation threshold.
use glam::DVec3;

#[derive(Clone, Copy)]
pub(super) struct Cell {
    pub ranges: [[f32; 2]; 2],
    pub origin: DVec3,
    pub steps: [DVec3; 2],
}

// Four corners, four projections onto edges, one interior stationary point,
// the center and at most 3x3 representable inputs around the local minimum.
pub(super) const PROBES_PER_CELL: usize = 19;

impl Cell {
    fn parameters(&self, uv: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| {
            let [a, b] = self.ranges[i].map(f64::from);
            (1. - uv[i]) * a + uv[i] * b
        })
    }

    /// Emit extrema of the ideal piecewise-affine model separately from
    /// samples of the stored scalar inputs. The latter use the actual f32
    /// accumulation order, which need not be affine, even within one cell.
    pub(super) fn visit(
        &self,
        mut model: impl FnMut([f64; 2], f64),
        mut sample: impl FnMut([f32; 2]) -> Result<(), String>,
    ) -> Result<(), String> {
        let [u, v] = self.steps;
        let [vary_u, vary_v] = self.ranges.map(|[lo, hi]| lo.next_up() < hi);
        let mut best = f64::INFINITY;
        let mut closest = [0.; 2];
        let mut consider = |s: f64, t: f64| -> Result<(), String> {
            let length = (self.origin + u * s + v * t).length();
            if !length.is_finite() {
                return Err("non-finite coupling distance".into());
            }
            let at = self.parameters([s, t]);
            model(at, length);
            let xy = at.map(|x| x as f32);
            if length < best {
                best = length;
                closest = xy;
            }
            sample(xy)
        };
        // Convexity places the maximum at a corner. A rank-deficient
        // minimum can also be reached on the boundary of the rectangle.
        for w in [0., 1.] {
            consider(0., w)?;
            consider(1., w)?;
            if vary_u && u.length_squared() > 0. {
                let s = -(self.origin + v * w).dot(u) / u.length_squared();
                if s > 0. && s < 1. {
                    consider(s, w)?;
                }
            }
            if vary_v && v.length_squared() > 0. {
                let t = -(self.origin + u * w).dot(v) / v.length_squared();
                if t > 0. && t < 1. {
                    consider(w, t)?;
                }
            }
        }
        if vary_u && vary_v {
            // Project -origin onto the plane of u and v. The cross product
            // avoids subtracting the two large terms of the Gram determinant.
            let n = u.cross(v);
            let den = n.length_squared();
            if den > 0. {
                let s = v.cross(self.origin).dot(n) / den;
                let t = self.origin.cross(u).dot(n) / den;
                if s > 0. && s < 1. && t > 0. && t < 1. {
                    consider(s, t)?;
                }
            }
            sample(self.parameters([0.5, 0.5]).map(|x| x as f32))?;
        }

        // A continuous zero between two scalar inputs alone does not prove
        // that either input makes the rounded points coincide.
        let neighbors = |x: f32| [x.next_down(), x, x.next_up()];
        for x in neighbors(closest[0]) {
            for y in neighbors(closest[1]) {
                if [x, y]
                    .iter()
                    .zip(self.ranges)
                    .all(|(z, [lo, hi])| (lo..=hi).contains(z))
                    && [x, y] != closest
                {
                    sample([x, y])?;
                }
            }
        }
        Ok(())
    }
}
