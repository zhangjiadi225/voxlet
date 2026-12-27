//! Oblique handscroll camera state, bookmark glides, and automated scroll-tour evaluation.

use glam::Vec3;
use voxlet_format::{CameraKeyframe, CameraPreset, EnvironmentSpec};

use crate::math::{apply_easing, lerp_angle, wrap_angle};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraState {
    pub target: Vec3,
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub ortho_height_voxels: f32,
}

impl From<&CameraPreset> for CameraState {
    fn from(p: &CameraPreset) -> Self {
        Self {
            target: Vec3::from_array(p.target),
            yaw_rad: p.yaw_rad,
            pitch_rad: p.pitch_rad,
            ortho_height_voxels: p.ortho_height_voxels,
        }
    }
}

pub(crate) fn validate_absolute(
    target: Vec3,
    yaw: f32,
    pitch: f32,
    height: f32,
) -> Result<(), String> {
    if !target.is_finite()
        || !yaw.is_finite()
        || !pitch.is_finite()
        || !height.is_finite()
        || height <= 0.
    {
        return Err("invalid orthographic camera".into());
    }
    Ok(())
}

impl CameraState {
    pub fn pan_planar(&mut self, dx: f32, dy: f32, env: &EnvironmentSpec) {
        let (sin_y, cos_y) = self.yaw_rad.sin_cos();
        let right = Vec3::new(cos_y, sin_y, 0.0);
        let forward = Vec3::new(-sin_y, cos_y, 0.0);
        self.target += right * dx + forward * dy;
        let min = Vec3::from_array(env.world_min);
        let max = Vec3::from_array(env.world_max);
        self.target = self.target.clamp(min, max);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.ortho_height_voxels = (self.ortho_height_voxels * factor).clamp(16.0, 1600.0);
    }

    pub fn orbit(&mut self, dyaw: f32, dpitch: f32) {
        self.yaw_rad = wrap_angle(self.yaw_rad + dyaw);
        self.pitch_rad = (self.pitch_rad + dpitch).clamp(0.20, 1.15);
    }

    /// Returns `(target, right, up, forward, half_w, half_h)` for the oblique orthographic frustum.
    pub fn ortho_basis(&self, aspect: f32) -> (Vec3, Vec3, Vec3, Vec3, f32, f32) {
        let (sin_y, cos_y) = self.yaw_rad.sin_cos();
        let (sin_p, cos_p) = self.pitch_rad.sin_cos();
        let right = Vec3::new(cos_y, sin_y, 0.0).normalize();
        let forward = Vec3::new(-sin_y * cos_p, cos_y * cos_p, -sin_p).normalize();
        let up = right.cross(forward).normalize();
        let half_h = self.ortho_height_voxels.max(16.0) * 0.5;
        let half_w = half_h * aspect.max(0.1);
        (self.target, right, up, forward, half_w, half_h)
    }
}

pub fn advance_camera_track(
    cam: &mut CameraState,
    goal: &mut Option<CameraState>,
    tour_playing: bool,
    scroll_tour: &[CameraKeyframe],
    time_ms: u64,
    dt_ms: f32,
) {
    if tour_playing && scroll_tour.len() >= 2 {
        let total_dur = scroll_tour.last().unwrap().time_ms.max(1);
        let cur_t = (time_ms % (total_dur as u64)) as u32;
        let mut idx = 0usize;
        for i in 0..scroll_tour.len() - 1 {
            if cur_t >= scroll_tour[i].time_ms && cur_t <= scroll_tour[i + 1].time_ms {
                idx = i;
                break;
            }
        }
        let a = &scroll_tour[idx];
        let b = &scroll_tour[idx + 1];
        let span = (b.time_ms.saturating_sub(a.time_ms)).max(1) as f32;
        let u = ((cur_t.saturating_sub(a.time_ms)) as f32 / span).clamp(0.0, 1.0);
        let e = apply_easing(b.easing, u);
        cam.target = Vec3::from_array(a.target).lerp(Vec3::from_array(b.target), e);
        cam.yaw_rad = lerp_angle(a.yaw_rad, b.yaw_rad, e);
        cam.pitch_rad = a.pitch_rad + (b.pitch_rad - a.pitch_rad) * e;
        cam.ortho_height_voxels =
            a.ortho_height_voxels + (b.ortho_height_voxels - a.ortho_height_voxels) * e;
    } else if let Some(g) = *goal {
        let alpha = 1.0 - (-dt_ms * 0.012).exp();
        cam.target = cam.target.lerp(g.target, alpha);
        cam.yaw_rad = lerp_angle(cam.yaw_rad, g.yaw_rad, alpha);
        cam.pitch_rad += (g.pitch_rad - cam.pitch_rad) * alpha;
        cam.ortho_height_voxels += (g.ortho_height_voxels - cam.ortho_height_voxels) * alpha;
        if cam.target.distance_squared(g.target) < 0.05
            && (cam.ortho_height_voxels - g.ortho_height_voxels).abs() < 0.05
        {
            *cam = g;
            *goal = None;
        }
    }
}
