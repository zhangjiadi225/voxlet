// Shared Uniforms, Storage Buffers, and G-Buffer Output Contracts

struct CameraUniform {
    view_proj: mat4x4<f32>,
    cam_origin: vec4<f32>,      // xyz = orthographic near-plane center, w = depth_span
    cam_right: vec4<f32>,       // xyz = right basis, w = half_ortho_w
    cam_up: vec4<f32>,          // xyz = up basis, w = half_ortho_h
    cam_forward: vec4<f32>,     // xyz = ray forward dir, w = world_per_pixel
    viewport_time: vec4<f32>,   // x = vw, y = vh, z = time_sec, w = night_blend
    wind_params: vec4<f32>,     // xy = wind_dir, z = wind_strength, w = light_count
    silk_day: vec4<f32>,
    silk_night: vec4<f32>,
    water_bounds: vec4<f32>,    // x = x_min, y = x_max, z = y_min, w = y_max
    water_params: vec4<f32>,    // x = surface_z, y = flow_x, z = flow_y, w = enabled (>0.5)
    water_deep: vec4<f32>,
    water_shallow: vec4<f32>,
    water_foam: vec4<f32>,
    effect_params: vec4<f32>,   // x = shatter_amount, y = shatter_phase, z = floor_z, w = mode
    morph_anchor_yaw: vec4<f32>,
    morph_size_pivot: vec4<f32>,
    surface_options: vec4<f32>, // x = raw surface albedo, y = staged light intensity
    morph_params: vec4<f32>,    // card morph: [blend, arc, px_sz, facing]; particle morph: [t_eased, arc, style, per_particle_blend_flag]
    hd2d_params: vec4<f32>,     // x = transparent_bg, y = parallax_strength, z = dof_strength, w = sprite_lighting
};

struct GpuMaterialSlot {
    day_rgba: vec4<f32>,
    night_rgba: vec4<f32>,
    params: vec4<f32>,          // x = emissive, y = roughness, z = wind_weight, w = kind
};

struct GpuPointLight {
    pos_radius: vec4<f32>,      // xyz = world pos, w = radius
    color_intensity: vec4<f32>, // rgb = color, w = intensity
};

@group(0) @binding(0) var<uniform> u_cam: CameraUniform;
@group(0) @binding(1) var<storage, read> s_palette: array<GpuMaterialSlot>;
@group(0) @binding(2) var<storage, read> s_voxel_pool: array<u32>;
@group(0) @binding(3) var<storage, read> s_lights: array<GpuPointLight>;

struct RaymarchedGbufferOutput {
    @builtin(frag_depth) depth: f32,
    @location(0) albedo_emissive: vec4<f32>,
    @location(1) normal_ao: vec4<f32>,
    @location(2) id_mat: vec4<f32>,
};

fn encode_outline_id(group_id: u32) -> vec2<f32> {
    let lo = f32(group_id & 255u) / 255.0;
    let hi = f32((group_id >> 8u) & 255u) / 255.0;
    return vec2<f32>(lo, hi);
}

fn resolve_material_color(slot_idx: u32) -> GpuMaterialSlot {
    return s_palette[min(slot_idx, 255u)];
}

fn compute_ortho_depth_raw(world_pos: vec3<f32>) -> f32 {
    return dot(world_pos - u_cam.cam_origin.xyz, u_cam.cam_forward.xyz) / u_cam.cam_origin.w;
}

fn compute_ortho_depth(world_pos: vec3<f32>) -> f32 {
    return clamp(compute_ortho_depth_raw(world_pos), 0.0001, 0.9999);
}

struct CameraRay {
    ro: vec3<f32>,
    rd: vec3<f32>,
};

fn compute_camera_ray(ndc_x: f32, ndc_y: f32) -> CameraRay {
    var ray: CameraRay;
    let p = u_cam.hd2d_params.y;
    if (p > 0.005) {
        let snapped_target = u_cam.cam_origin.xyz + u_cam.cam_forward.xyz * (u_cam.cam_origin.w * 0.5);
        let fov_y = 0.003 + p * 0.48;
        let focus_dist = u_cam.cam_up.w / max(tan(fov_y * 0.5), 1e-4);
        let persp_origin = snapped_target - u_cam.cam_forward.xyz * focus_dist;
        let focal_pt = snapped_target
            + u_cam.cam_right.xyz * (ndc_x * u_cam.cam_right.w)
            + u_cam.cam_up.xyz * (ndc_y * u_cam.cam_up.w);
        ray.ro = persp_origin;
        ray.rd = normalize(focal_pt - persp_origin);
    } else {
        ray.ro = u_cam.cam_origin.xyz
            + u_cam.cam_right.xyz * (ndc_x * u_cam.cam_right.w)
            + u_cam.cam_up.xyz * (ndc_y * u_cam.cam_up.w);
        ray.rd = u_cam.cam_forward.xyz;
    }
    return ray;
}

fn read_pool_byte(byte_idx: u32) -> u32 {
    let word = s_voxel_pool[byte_idx >> 2u];
    let shift = (byte_idx & 3u) * 8u;
    return (word >> shift) & 255u;
}
