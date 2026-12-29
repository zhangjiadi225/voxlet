//! Texel-snapped oblique handscroll camera uniform & frustum bounds calculation.

use glam::{Mat4, Vec3, Vec4};
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::{CameraState, SimFrameSnapshot};

use crate::types::{rgba8_to_f32, CameraUniformGpu};

impl crate::VoxletGpuRenderer {
    /// The same texel snapping as a draw, without allocating a device or output.
    /// Lighting affects shading only, never the projection matrix.
    pub fn sample_projection(
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        [width, height]: [u32; 2],
        pixel_upscale: u32,
    ) -> Mat4 {
        let scale = snapshot.pixel_upscale_override.unwrap_or(pixel_upscale);
        let (vw, vh) = Self::view_size(scale, width, height);
        let frustum = compute_camera_frustum(bundle, snapshot, vw, vh, 0);
        Mat4::from_cols_array_2d(&frustum.uniform.view_proj)
    }
}

/// Projects a world-space point into normalized `[0..1]^2` viewport coordinates (`(0,0)` top-left),
/// matching the exact camera projection used by the pixel overlay pass.
pub fn project_world_to_screen_uv(
    cam: &CameraState,
    aspect: f32,
    parallax_strength: f32,
    world_pos: [f32; 3],
) -> Option<[f32; 2]> {
    let (sin_y, cos_y) = cam.yaw_rad.sin_cos();
    let (sin_p, cos_p) = cam.pitch_rad.sin_cos();

    let cam_right = Vec3::new(cos_y, sin_y, 0.0).normalize();
    let cam_forward = Vec3::new(-sin_y * cos_p, cos_y * cos_p, -sin_p).normalize();
    let cam_up = cam_right.cross(cam_forward).normalize();

    let ortho_h = cam.ortho_height_voxels.max(16.0);
    let ortho_w = ortho_h * aspect.max(0.1);
    let half_w = ortho_w * 0.5;
    let half_h = ortho_h * 0.5;

    let depth_half = 2200.0f32;
    let depth_span = depth_half * 2.0;
    let cam_origin = cam.target - cam_forward * depth_half;

    let p = parallax_strength.clamp(0.0, 1.0);
    let view_proj = if p > 0.005 {
        let fov_y = 0.003 + p * 0.48;
        let tan_half = (fov_y * 0.5).tan();
        let focus_dist = half_h / tan_half.max(1e-4);
        let persp_origin = cam.target - cam_forward * focus_dist;
        let p_view = Mat4::look_to_rh(persp_origin, cam_forward, cam_up);
        let p_proj = Mat4::perspective_rh(
            fov_y,
            aspect.max(0.1),
            (focus_dist - 1200.0).max(2.0),
            focus_dist + 2400.0,
        );
        p_proj * p_view
    } else {
        let view = Mat4::look_to_rh(cam_origin, cam_forward, cam_up);
        let proj = Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, 0.0, depth_span);
        proj * view
    };

    let clip = view_proj * Vec4::new(world_pos[0], world_pos[1], world_pos[2], 1.0);
    if clip.w.abs() < 1e-5 || clip.w < 0.0 {
        return None;
    }
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    if !ndc_x.is_finite() || !ndc_y.is_finite() {
        return None;
    }
    Some([
        (ndc_x * 0.5 + 0.5).clamp(0.0, 1.0),
        (0.5 - ndc_y * 0.5).clamp(0.0, 1.0),
    ])
}

pub(crate) struct FrustumBasis {
    pub uniform: CameraUniformGpu,
    pub snapped_target: Vec3,
    pub cam_right: Vec3,
    pub cam_up: Vec3,
    pub half_w: f32,
    pub half_h: f32,
}

pub(crate) fn compute_camera_frustum(
    bundle: &VoxletWorldBundle,
    snap: &SimFrameSnapshot,
    vw: u32,
    vh: u32,
    light_count: u32,
) -> FrustumBasis {
    let cam: CameraState = snap.camera;
    let (sin_y, cos_y) = cam.yaw_rad.sin_cos();
    let (sin_p, cos_p) = cam.pitch_rad.sin_cos();

    let cam_right = Vec3::new(cos_y, sin_y, 0.0).normalize();
    let cam_forward = Vec3::new(-sin_y * cos_p, cos_y * cos_p, -sin_p).normalize();
    let cam_up = cam_right.cross(cam_forward).normalize();

    let ortho_h = cam.ortho_height_voxels.max(16.0);
    let world_per_pixel = ortho_h / (vh.max(1) as f32);
    let ortho_w = world_per_pixel * (vw as f32);
    let half_w = ortho_w * 0.5;
    let half_h = ortho_h * 0.5;

    let u_proj = cam.target.dot(cam_right);
    let v_proj = cam.target.dot(cam_up);
    let w_proj = cam.target.dot(cam_forward);
    let snapped_u = (u_proj / world_per_pixel).round() * world_per_pixel;
    let snapped_v = (v_proj / world_per_pixel).round() * world_per_pixel;
    let snapped_target = cam_right * snapped_u + cam_up * snapped_v + cam_forward * w_proj;

    let depth_half = 2200.0f32;
    let depth_span = depth_half * 2.0;
    let cam_origin = snapped_target - cam_forward * depth_half;

    let hd2d_params = [
        if snap.transparent_bg { 1.0 } else { 0.0 },
        snap.parallax_strength.clamp(0.0, 1.0),
        snap.dof_strength.clamp(0.0, 1.0),
        snap.sprite_lighting.clamp(0.0, 1.0),
    ];

    let view = Mat4::look_to_rh(cam_origin, cam_forward, cam_up);
    let proj = Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, 0.0, depth_span);
    let view_proj = if hd2d_params[1] > 0.005 {
        let p = hd2d_params[1];
        // Smoothly widen vertical FOV while matching focal plane scale at `snapped_target`.
        let fov_y = 0.003 + p * 0.48;
        let tan_half = (fov_y * 0.5).tan();
        let focus_dist = half_h / tan_half.max(1e-4);
        let persp_origin = snapped_target - cam_forward * focus_dist;
        let persp_view = Mat4::look_to_rh(persp_origin, cam_forward, cam_up);
        let aspect = (vw as f32) / (vh.max(1) as f32);
        let z_near = (focus_dist - depth_half).max(1.0);
        let z_far = focus_dist + depth_half;
        Mat4::perspective_rh(fov_y, aspect, z_near, z_far) * persp_view
    } else {
        proj * view
    };

    let env = &bundle.environment;
    let (water_bounds, water_params, water_deep, water_shallow, water_foam) =
        if let Some(w) = &env.water {
            (
                [w.x_min, w.x_max, w.y_min, w.y_max],
                [w.surface_z, w.flow_velocity[0], w.flow_velocity[1], 1.0],
                rgba8_to_f32(w.deep_color_rgba),
                rgba8_to_f32(w.shallow_color_rgba),
                rgba8_to_f32(w.foam_color_rgba),
            )
        } else {
            ([0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4])
        };

    let uniform = CameraUniformGpu {
        view_proj: view_proj.to_cols_array_2d(),
        cam_origin: [cam_origin.x, cam_origin.y, cam_origin.z, depth_span],
        cam_right: [cam_right.x, cam_right.y, cam_right.z, half_w],
        cam_up: [cam_up.x, cam_up.y, cam_up.z, half_h],
        cam_forward: [cam_forward.x, cam_forward.y, cam_forward.z, world_per_pixel],
        viewport_time: [
            vw as f32,
            vh as f32,
            snap.time_ms as f32 * 0.001,
            snap.night_blend,
        ],
        wind_params: [
            snap.wind_dir.x,
            snap.wind_dir.y,
            snap.wind_strength,
            light_count as f32,
        ],
        silk_day: rgba8_to_f32(env.silk_bg_day_rgba),
        silk_night: rgba8_to_f32(env.silk_bg_night_rgba),
        water_bounds,
        water_params,
        water_deep,
        water_shallow,
        water_foam,
        effect_params: [
            snap.shatter_amount,
            snap.shatter_phase,
            env.base_ground_z,
            snap.shatter_mode as f32,
        ],
        morph_anchor_yaw: [0.0; 4],
        morph_size_pivot: [0.0; 4],
        surface_options: [
            0.0,
            snap.staging
                .as_ref()
                .and_then(|s| s.lighting)
                .map_or(1., |k| k.intensity),
            0.0,
            0.0,
        ],
        morph_params: [0.0; 4],
        hd2d_params,
    };

    FrustumBasis {
        uniform,
        snapped_target,
        cam_right,
        cam_up,
        half_w,
        half_h,
    }
}
