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
