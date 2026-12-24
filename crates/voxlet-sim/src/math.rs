//! Interpolation, angle wrapping, and signed smoothstep math primitives.

use voxlet_format::EasingKind;

pub fn apply_easing(kind: EasingKind, t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    match kind {
        EasingKind::Linear => u,
        EasingKind::EaseInOutSine => -(std::f32::consts::PI * u).cos() * 0.5 + 0.5,
        EasingKind::EaseOutCubic => 1.0 - (1.0 - u).powi(3),
        EasingKind::EaseInOutCubic => {
            if u < 0.5 {
                4.0 * u * u * u
            } else {
                1.0 - (-2.0 * u + 2.0).powi(3) * 0.5
            }
        }
        EasingKind::StepHold => 0.0,
    }
}

pub fn wrap_angle(rad: f32) -> f32 {
    let two_pi = std::f32::consts::TAU;
    let mut a = (rad + std::f32::consts::PI).rem_euclid(two_pi);
    if a <= 0.0 {
        a += two_pi;
    }
    a - std::f32::consts::PI
}

pub fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    wrap_angle(a + wrap_angle(b - a) * t)
}

/// Signed smoothstep supporting both ascending (`edge0 < edge1`) and descending (`edge0 > edge1`) windows.
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-5 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Evaluates a CSS/animation `cubic-bezier(p1x, p1y, p2x, p2y)` curve at normalized time `x in [0, 1]`.
/// Supports spring overshoot (`y < 0` or `y > 1`). Uses Newton-Raphson with bisection fallback.
pub fn eval_cubic_bezier(p1x: f32, p1y: f32, p2x: f32, p2y: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let p1x = p1x.clamp(0.0, 1.0);
    let p2x = p2x.clamp(0.0, 1.0);

    let bez = |u: f32, c1: f32, c2: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * c1 + 3.0 * inv * u * u * c2 + u * u * u
    };
    let dbez = |u: f32, c1: f32, c2: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * c1 + 6.0 * inv * u * (c2 - c1) + 3.0 * u * u * (1.0 - c2)
    };

    // Newton-Raphson fast path
    let mut u = x;
    let mut converged = false;
    for _ in 0..6 {
        let err = bez(u, p1x, p2x) - x;
        if err.abs() < 1e-4 {
            converged = true;
            break;
        }
        let slope = dbez(u, p1x, p2x);
        if slope.abs() < 1e-5 {
            break;
        }
        u = (u - err / slope).clamp(0.0, 1.0);
    }

    // Bisection fallback guarantees monotonic convergence on steep/flat curves
    if !converged {
        let mut lo = 0.0f32;
        let mut hi = 1.0f32;
        u = x;
        for _ in 0..12 {
            let val = bez(u, p1x, p2x);
            if (val - x).abs() < 1e-4 {
                break;
            }
            if val < x {
                lo = u;
            } else {
                hi = u;
            }
            u = 0.5 * (lo + hi);
        }
    }

    bez(u, p1y, p2y)
}
