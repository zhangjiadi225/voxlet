//! Arc-length parameterized 3D navigation splines and multi-layer elevation sampling.

use glam::{Vec2, Vec3};
use voxlet_format::{EnvironmentSpec, NavSpline, SurfaceMode};

#[derive(Debug, Clone)]
pub struct CompiledSpline {
    pub id: String,
    pub closed_loop: bool,
    pub surface_mode: SurfaceMode,
    points: Vec<Vec3>,
    cumulative_len: Vec<f32>,
    pub total_length: f32,
}

impl CompiledSpline {
    pub fn from_spec(spec: &NavSpline) -> Self {
        let mut pts: Vec<Vec3> = spec.waypoints.iter().copied().map(Vec3::from_array).collect();
        if pts.is_empty() {
            pts.push(Vec3::ZERO);
        }
        if spec.closed_loop && pts.len() >= 2 && pts.first() != pts.last() {
            pts.push(pts[0]);
        }
        let mut cum = Vec::with_capacity(pts.len());
        let mut acc = 0.0f32;
        cum.push(0.0);
        for i in 1..pts.len() {
            acc += pts[i].distance(pts[i - 1]);
            cum.push(acc);
        }
        Self {
            id: spec.id.clone(),
            closed_loop: spec.closed_loop,
            surface_mode: spec.surface_mode,
            points: pts,
            cumulative_len: cum,
            total_length: acc.max(1e-3),
        }
    }

    /// Samples `(position, tangent_dir_xy, yaw_rad)` at normalized arc-length `u` (`0.0 .. 1.0`).
    pub fn sample(&self, raw_u: f32, lateral_offset: f32) -> (Vec3, f32) {
        if self.points.len() <= 1 {
            return (self.points[0], 0.0);
        }
        let u = if self.closed_loop {
            raw_u.rem_euclid(1.0)
        } else {
            raw_u.clamp(0.0, 1.0)
        };
        let target_dist = u * self.total_length;

        let mut seg_idx = 0usize;
        for i in 0..self.cumulative_len.len() - 1 {
            if target_dist >= self.cumulative_len[i] && target_dist <= self.cumulative_len[i + 1] {
                seg_idx = i;
                break;
            }
        }
        let d0 = self.cumulative_len[seg_idx];
        let d1 = self.cumulative_len[seg_idx + 1];
        let seg_len = (d1 - d0).max(1e-5);
        let local_t = ((target_dist - d0) / seg_len).clamp(0.0, 1.0);

        let a = self.points[seg_idx];
        let b = self.points[seg_idx + 1];
        let pos = a.lerp(b, local_t);
        let tangent = (b - a).truncate().try_normalize().unwrap_or(Vec2::X);
        let right = Vec2::new(tangent.y, -tangent.x);
        let shifted_xy = pos.truncate() + right * lateral_offset;
        let yaw = tangent.y.atan2(tangent.x);
        (Vec3::new(shifted_xy.x, shifted_xy.y, pos.z), yaw)
    }
}

pub fn sample_environment_z(
    env: &EnvironmentSpec,
    x: f32,
    y: f32,
    raw_z: f32,
    mode: SurfaceMode,
) -> f32 {
    match mode {
        SurfaceMode::Free3D => raw_z,
        SurfaceMode::WaterBuoyant => env
            .water
            .as_ref()
            .map(|w| w.surface_z)
            .unwrap_or(env.base_ground_z),
        SurfaceMode::ElevatedOrGround => {
            for deck in &env.elevated_decks {
                if let Some(dz) = deck.sample_z(x, y) {
                    return dz;
                }
            }
            sample_ground_grid_z(env, x, y)
        }
        SurfaceMode::Ground => sample_ground_grid_z(env, x, y),
    }
}

fn sample_ground_grid_z(env: &EnvironmentSpec, x: f32, y: f32) -> f32 {
    let [gw, gd] = env.height_grid_dims;
    if gw < 2 || gd < 2 || env.height_grid_z.len() < (gw * gd) as usize {
        return env.base_ground_z;
    }
    let span_x = (env.world_max[0] - env.world_min[0]).max(1e-3);
    let span_y = (env.world_max[1] - env.world_min[1]).max(1e-3);
    let ux = ((x - env.world_min[0]) / span_x).clamp(0.0, 1.0) * (gw - 1) as f32;
    let uy = ((y - env.world_min[1]) / span_y).clamp(0.0, 1.0) * (gd - 1) as f32;

    let x0 = (ux.floor() as u32).min(gw - 1);
    let y0 = (uy.floor() as u32).min(gd - 1);
    let x1 = (x0 + 1).min(gw - 1);
    let y1 = (y0 + 1).min(gd - 1);
    let tx = ux - x0 as f32;
    let ty = uy - y0 as f32;

    let idx = |ix: u32, iy: u32| -> usize { (iy * gw + ix) as usize };
    let z00 = env.height_grid_z[idx(x0, y0)];
    let z10 = env.height_grid_z[idx(x1, y0)];
    let z01 = env.height_grid_z[idx(x0, y1)];
    let z11 = env.height_grid_z[idx(x1, y1)];

    let z0 = z00 + (z10 - z00) * tx;
    let z1 = z01 + (z11 - z01) * tx;
    z0 + (z1 - z0) * ty
}
