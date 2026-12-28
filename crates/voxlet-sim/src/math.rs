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

pub use voxlet_format::eval_cubic_bezier;
