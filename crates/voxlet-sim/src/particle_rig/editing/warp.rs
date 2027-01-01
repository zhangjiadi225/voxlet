//! Differentiable radial inverse warp composition for live particle-rig editing layers.

use super::super::{grid_size, Actor};
use super::{Layer, Motion, Wave};

const NEUTRAL_OFFSET_EPS: f32 = 1e-6;
const NEUTRAL_SCALE_EPS: f32 = 1e-6;
const NEUTRAL_ANGLE_EPS: f32 = 1e-6;

/// Composes local shape and motion warp fields from `layers` onto `actor.outer`.
///
/// Expects `actor` to hold a freshly evaluated neutral base pose from
/// `evaluate::evaluate(actor)` before composition. Each active layer builds a
/// smooth compactly supported radial inverse transform centered on the current
/// projected position of `layer.key` (including when occluded by an overlay) and
/// resamples the prior `actor.outer` displacement through `scratch`.
pub(super) fn compose(actor: &mut Actor, layers: &[Layer], time: f64, scratch: &mut Vec<[f32; 2]>) {
    if layers.is_empty() {
        return;
    }

    let size = actor.rig.size();
    let step = actor.rig.step();
    let [nx_u32, ny_u32] = grid_size(size, step);
    let nx = nx_u32 as usize;
    let ny = ny_u32 as usize;
    let Some(expected_len) = nx.checked_mul(ny) else {
        return;
    };
    if step == 0 || nx == 0 || ny == 0 || actor.outer.len() != expected_len {
        return;
    }

    let step_f = step as f32;
    let inv_step = 1.0 / step_f;
    let max_grid_x = ((nx - 1) as f32) * step_f;
    let max_grid_y = ((ny - 1) as f32) * step_f;

    for layer in layers {
        if layer.shape.is_none() && layer.motion.is_none() {
            continue;
        }

        let radius = layer.radius;
        if !radius.is_finite() || radius <= 0.0 {
            continue;
        }

        let (shape_offset, scale, angle_deg) = match &layer.shape {
            Some(shape) => (shape.offset, shape.scale, shape.angle),
            None => ([0.0, 0.0], [1.0, 1.0], 0.0),
        };
        let motion_delta = match &layer.motion {
            Some(motion) => evaluate_motion(actor, motion, time),
            None => [0.0, 0.0],
        };

        let total_offset = [
            shape_offset[0] + motion_delta[0],
            shape_offset[1] + motion_delta[1],
        ];
        if !total_offset[0].is_finite()
            || !total_offset[1].is_finite()
            || !scale[0].is_finite()
            || !scale[1].is_finite()
            || scale[0] <= 0.0
            || scale[1] <= 0.0
            || !angle_deg.is_finite()
        {
            continue;
        }

        let has_offset = total_offset[0].abs() > NEUTRAL_OFFSET_EPS
            || total_offset[1].abs() > NEUTRAL_OFFSET_EPS;
        let has_scale_x = (scale[0] - 1.0).abs() > NEUTRAL_SCALE_EPS;
        let has_scale_y = (scale[1] - 1.0).abs() > NEUTRAL_SCALE_EPS;
        let has_rotation = angle_deg.abs() > NEUTRAL_ANGLE_EPS;

        // Skip neutral layers so static or zero-amplitude layers never perturb the base grid.
        if !has_offset && !has_scale_x && !has_scale_y && !has_rotation {
            continue;
        }

        // Project through the current grids regardless of overlay occlusion so blinking
        // or temporary overlays do not cause warp layers to pop off.
        let Ok(proj) = actor.project(&layer.key) else {
            continue;
        };
        let center_prev = proj.xy;
        if !center_prev[0].is_finite() || !center_prev[1].is_finite() || !proj.residual.is_finite()
        {
            continue;
        }

        let center_new = [
            center_prev[0] + total_offset[0],
            center_prev[1] + total_offset[1],
        ];
        let min_x = center_new[0] - radius;
        let max_x = center_new[0] + radius;
        let min_y = center_new[1] - radius;
        let max_y = center_new[1] + radius;

        // Skip when the support disc does not intersect any grid sample node.
        if max_x < 0.0 || max_y < 0.0 || min_x > max_grid_x || min_y > max_grid_y {
            continue;
        }

        // Cover the full grid extent including the last column/row at `(nx - 1) * step`
        // and `(ny - 1) * step`, which may extend slightly past `size - 1`.
        let gx_min = (min_x * inv_step).floor().clamp(0.0, (nx - 1) as f32) as usize;
        let gx_max = (max_x * inv_step).ceil().clamp(0.0, (nx - 1) as f32) as usize;
        let gy_min = (min_y * inv_step).floor().clamp(0.0, (ny - 1) as f32) as usize;
        let gy_max = (max_y * inv_step).ceil().clamp(0.0, (ny - 1) as f32) as usize;

        scratch.clear();
        scratch.extend_from_slice(&actor.outer);

        let inv_r2 = 1.0 / (radius * radius);
        let angle_rad = angle_deg.to_radians();

        for gy in gy_min..=gy_max {
            let py = (gy as f32) * step_f;
            let uy = py - center_new[1];
            let uy2 = uy * uy;
            let row_offset = gy * nx;

            for gx in gx_min..=gx_max {
                let px = (gx as f32) * step_f;
                let ux = px - center_new[0];
                let rho2 = (ux * ux + uy2) * inv_r2;
                if rho2 >= 1.0 {
                    continue;
                }

                // Smooth C1-at-boundary, C-infinity-at-center radial falloff with no hard edge.
                let one_minus = 1.0 - rho2;
                let weight = one_minus * one_minus;

                let (rx, ry) = if has_rotation {
                    let (sin_a, cos_a) = (-weight * angle_rad).sin_cos();
                    (ux * cos_a - uy * sin_a, ux * sin_a + uy * cos_a)
                } else {
                    (ux, uy)
                };

                let vx = if has_scale_x {
                    rx * scale[0].powf(-weight)
                } else {
                    rx
                };
                let vy = if has_scale_y {
                    ry * scale[1].powf(-weight)
                } else {
                    ry
                };

                let prev_x = center_new[0] - weight * total_offset[0] + vx;
                let prev_y = center_new[1] - weight * total_offset[1] + vy;
                let prev_disp = sample_grid(scratch, nx, ny, prev_x * inv_step, prev_y * inv_step);

                actor.outer[row_offset + gx] =
                    [(prev_x - px) + prev_disp[0], (prev_y - py) + prev_disp[1]];
            }
        }
    }
}

/// Evaluates the instantaneous pixel offset produced by a [`Motion`] component.
fn evaluate_motion(actor: &Actor, motion: &Motion, time: f64) -> [f32; 2] {
    if let Some(channel_name) = motion.channel.as_deref() {
        let value = actor.controls.get(channel_name).copied().unwrap_or(0.0);
        if !value.is_finite() {
            return [0.0, 0.0];
        }
        return [motion.amplitude[0] * value, motion.amplitude[1] * value];
    }

    if !time.is_finite() || !motion.hz.is_finite() || !motion.phase.is_finite() {
        return [0.0, 0.0];
    }

    // Reduce cycles modulo 1 before multiplying by TAU to keep trig accurate at large `time`.
    let cycles = (time * f64::from(motion.hz)).rem_euclid(1.0);
    let theta = cycles * std::f64::consts::TAU + f64::from(motion.phase).to_radians();

    match motion.kind {
        Wave::Sine => {
            let s = theta.sin() as f32;
            [motion.amplitude[0] * s, motion.amplitude[1] * s]
        }
        Wave::Orbit => [
            motion.amplitude[0] * (theta.sin() as f32),
            motion.amplitude[1] * (theta.cos() as f32),
        ],
    }
}

/// Bilinearly samples a 2D displacement grid in grid-node coordinates `(u, v)`,
/// matching `sample.rs` clamping behavior at grid boundaries.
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
