//! Shared symmetric 2D/3D systems for cameras and local reference surfaces.
use glam::{DMat3, DVec3};

pub(super) fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// Jacobi rotations. In dimension two, leave the unused Z axis untouched.
/// An indefinite fit must still diagonalize so the caller can reject it.
pub(super) fn diagonalize(mut gram: DMat3, dimensions: usize) -> (DVec3, DMat3) {
    let mut basis = DMat3::IDENTITY;
    let scale = gram
        .to_cols_array()
        .into_iter()
        .fold(0.0_f64, |m, x| m.max(x.abs()));
    for _ in 0..16 {
        let mut changed = false;
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if q >= dimensions || gram.col(p)[q].abs() <= 1e-15 * scale {
                continue;
            }
            let angle = 0.5 * (2. * gram.col(p)[q]).atan2(gram.col(q)[q] - gram.col(p)[p]);
            let (s, c) = angle.sin_cos();
            let mut turn = DMat3::IDENTITY;
            turn.col_mut(p)[p] = c;
            turn.col_mut(q)[q] = c;
            turn.col_mut(p)[q] = -s;
            turn.col_mut(q)[p] = s;
            gram = turn.transpose() * gram * turn;
            basis *= turn;
            changed = true;
        }
        if !changed {
            break;
        }
    }
    (
        DVec3::new(gram.x_axis.x, gram.y_axis.y, gram.z_axis.z),
        basis,
    )
}

/// Solve only when the system is positive definite and all three directions
/// carry information. Always report the weakest axis relative to the strongest.
pub(super) fn solve_positive(a: DMat3, b: DVec3) -> (Option<DVec3>, f64) {
    let (e, q) = diagonalize(a, 3);
    let relative = if e.max_element() > 0. {
        (e.min_element() / e.max_element()).clamp(0., 1.)
    } else {
        0.
    };
    if !e.is_finite() || relative <= 1e-10 {
        return (None, relative);
    }
    let x = q * ((q.transpose() * b) / e);
    (x.is_finite().then_some(x), relative)
}
