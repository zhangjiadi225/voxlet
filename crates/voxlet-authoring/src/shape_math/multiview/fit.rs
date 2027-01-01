//! Small weighted normal systems with rank and weak-axis diagnostics.

use glam::{DMat3, DVec3};
use serde::Serialize;

pub(super) struct System {
    gram: DMat3,
    rhs: DVec3,
}

impl Default for System {
    fn default() -> Self {
        Self {
            gram: DMat3::ZERO,
            rhs: DVec3::ZERO,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Conditioning {
    pub rank: usize,
    pub dimensions: usize,
    pub condition: Option<f64>,
    /// One standard deviation along the least constrained axis, under
    /// the reported weights, not a guarantee about correspondence error.
    pub weak_sigma: Option<f64>,
}

pub(super) struct Solution {
    pub info: Conditioning,
    pub value: Option<DVec3>,
    /// Rank-two point observations constrain a line in world space. Its
    /// representative serves residual calculations only and never leaves the fit.
    pub line: Option<(DVec3, DVec3)>,
    pub weak_axis: Option<DVec3>,
    pub strong_axis: Option<DVec3>,
}

impl System {
    pub fn add(&mut self, row: DVec3, value: f64, weight: f64) {
        let scaled = weight * row;
        self.gram += DMat3::from_cols(scaled * row.x, scaled * row.y, scaled * row.z);
        self.rhs += scaled * value;
    }

    /// Jacobi rotations diagonalize the 2×2 or 3×3 symmetric normal matrix.
    /// Do not fill a missing axis with the minimum-norm (typically zero) answer.
    pub fn solve(&self, dimensions: usize) -> Solution {
        let (values, basis) = crate::shape_math::linalg::diagonalize(self.gram, dimensions);
        let scale = values.x + values.y + values.z;
        let mut rank = 0;
        let mut max = 0.0_f64;
        let mut min = f64::INFINITY;
        let mut estimate = DVec3::ZERO;
        for i in 0..dimensions {
            let lambda = values[i];
            if lambda > scale * 1e-10 {
                rank += 1;
                max = max.max(lambda);
                min = min.min(lambda);
                estimate += basis.col(i) * (basis.col(i).dot(self.rhs) / lambda);
            }
        }
        let ok = rank == dimensions && estimate.is_finite();
        // A null axis is useful even when the point has no unique solution.
        // Do not ascribe a direction to repeated eigenvalues split only by
        // the input camera basis's single-precision rounding.
        let (mut weak_axis, mut strong_axis) = (None, None);
        if dimensions == 3 {
            let mut order = [0, 1, 2];
            let eigenvalue = |i: usize| values[i];
            order.sort_by(|&a, &b| eigenvalue(a).total_cmp(&eigenvalue(b)));
            let [lo, mid, hi] = order;
            let gap = scale * f64::from(f32::EPSILON);
            if eigenvalue(mid) - eigenvalue(lo) > gap {
                weak_axis = Some(basis.col(lo));
            }
            if eigenvalue(hi) - eigenvalue(mid) > gap {
                strong_axis = Some(basis.col(hi));
            }
        }
        Solution {
            value: ok.then_some(estimate),
            line: weak_axis
                .filter(|_| dimensions == 3 && rank == 2 && estimate.is_finite())
                .map(|axis| (estimate, axis)),
            weak_axis,
            strong_axis,
            info: Conditioning {
                rank,
                dimensions,
                condition: ok.then(|| (max / min).sqrt()),
                weak_sigma: ok.then(|| min.sqrt().recip()),
            },
        }
    }
}
