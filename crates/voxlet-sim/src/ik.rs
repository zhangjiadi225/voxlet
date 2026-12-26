//! Analytic 3D two-bone inverse kinematics returning joint position and segment orientations.

use glam::{Mat3, Quat, Vec3};

#[derive(Debug, Clone, Copy)]
pub struct TwoBoneIkSolution {
    pub root_pos: Vec3,
    pub mid_pos: Vec3,
    pub end_pos: Vec3,
    /// World orientation whose local `+Z` points from `mid -> root` (or `root -> mid` upward/downward brick axis).
    /// Convention: limb bricks are authored standing upright along local `+Z` (`z = 0..H`), pivot at `[0.5, 0.5, 1.0]` (top joint)
    /// or `[0.5, 0.5, 0.0]` (bottom). Here `upper_rot` aligns local `-Z` with `root -> mid` (hanging limb) or `+Z` with `mid -> root`!
    pub upper_rot: Quat,
    pub lower_rot: Quat,
}

/// Orthonormal basis whose `+Z` axis aligns with `up_dir` and `+Y` prefers `forward_hint`.
pub fn basis_from_z_and_hint(z_axis_raw: Vec3, y_hint_raw: Vec3) -> Quat {
    let z_axis = z_axis_raw.try_normalize().unwrap_or(Vec3::Z);
    let mut y_axis = y_hint_raw - z_axis * y_hint_raw.dot(z_axis);
    if y_axis.length_squared() < 1e-6 {
        let fallback = if z_axis.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
        y_axis = fallback - z_axis * fallback.dot(z_axis);
    }
    let y_axis = y_axis.try_normalize().unwrap_or(Vec3::Y);
    let x_axis = y_axis.cross(z_axis).try_normalize().unwrap_or(Vec3::X);
    let y_ortho = z_axis.cross(x_axis);
    Quat::from_mat3(&Mat3::from_cols(x_axis, y_ortho, z_axis)).normalize()
}

pub fn solve_two_bone_ik(
    root: Vec3,
    target: Vec3,
    upper_len: f32,
    lower_len: f32,
    pole_hint_world: Vec3,
) -> TwoBoneIkSolution {
    let delta = target - root;
    let raw_dist = delta.length().max(1e-5);
    let dir = delta / raw_dist;

    let u_len = upper_len.max(1e-3);
    let l_len = lower_len.max(1e-3);
    let min_reach = (u_len - l_len).abs() + 1e-3;
    let max_reach = (u_len + l_len - 1e-3).max(min_reach);
    let clamped_dist = raw_dist.clamp(min_reach, max_reach);

    let cos_a =
        ((u_len * u_len + clamped_dist * clamped_dist - l_len * l_len) / (2.0 * u_len * clamped_dist))
            .clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();

    let mut bend_perp = pole_hint_world - dir * pole_hint_world.dot(dir);
    if bend_perp.length_squared() < 1e-6 {
        let fallback = if dir.z.abs() < 0.9 {
            Vec3::new(-dir.y, dir.x, 0.0)
        } else {
            Vec3::X
        };
        bend_perp = fallback - dir * fallback.dot(dir);
    }
    let bend_perp = bend_perp.try_normalize().unwrap_or(Vec3::Y);

    let mid = root + dir * (u_len * cos_a) + bend_perp * (u_len * sin_a);
    let end = mid + (target - mid).try_normalize().unwrap_or(dir) * l_len;

    // Limb bricks are authored from joint (`z = H` at top pivot `[0.5, 0.5, 1.0]`) down to tip (`z = 0`),
    // so local `+Z` points from distal -> proximal (`mid -> root`, `end -> mid`).
    let upper_rot = basis_from_z_and_hint(root - mid, bend_perp);
    let lower_rot = basis_from_z_and_hint(mid - end, bend_perp);

    TwoBoneIkSolution {
        root_pos: root,
        mid_pos: mid,
        end_pos: end,
        upper_rot,
        lower_rot,
    }
}
