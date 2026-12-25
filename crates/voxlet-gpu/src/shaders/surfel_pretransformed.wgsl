// Pre-Transformed Surfel Draw & 2-Pass EWA Shaders (reads 32B compacted output from `cs_surfel_pretransform`)

const PRE_EWA_SUPPORT_SCALE: f32 = 1.28;

struct PretransformedSurfelIn {
    pos_radius: vec4<f32>,
    packed_meta: vec4<u32>,
};

@group(1) @binding(0) var<storage, read> s_pretransformed_in: array<PretransformedSurfelIn>;

struct PreSurfelVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) world_normal: vec3<f32>,
    @location(1) @interpolate(flat) albedo_emissive: vec4<f32>,
    @location(2) @interpolate(flat) pbr_meta: vec4<f32>,
    @location(3) local_uv: vec2<f32>,
};

struct PreEwaDepthVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
    @location(1) @interpolate(flat) outline_id_rg: vec2<f32>,
};

struct PreEwaAccumVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
    @location(1) @interpolate(flat) world_normal: vec3<f32>,
    @location(2) @interpolate(flat) albedo_emissive: vec4<f32>,
    @location(3) @interpolate(flat) pbr_flags: vec4<f32>,
};

struct PreEwaAccumOut {
    @location(0) ewa_albedo: vec4<f32>,
    @location(1) ewa_normal: vec4<f32>,
    @location(2) ewa_pbr: vec4<f32>,
};

struct PreSurfelGbufferOutput {
    @location(0) albedo_emissive: vec4<f32>,
    @location(1) normal_ao: vec4<f32>,
    @location(2) id_mat: vec4<f32>,
};

fn pre_oct_decode(ox_u8: u32, oy_u8: u32) -> vec3<f32> {
    let x = (f32(ox_u8) / 255.0) * 2.0 - 1.0;
    let y = (f32(oy_u8) / 255.0) * 2.0 - 1.0;
    let z = 1.0 - abs(x) - abs(y);
    var nx = x;
    var ny = y;
    if (z < 0.0) {
        nx = (1.0 - abs(y)) * select(-1.0, 1.0, x >= 0.0);
        ny = (1.0 - abs(x)) * select(-1.0, 1.0, y >= 0.0);
    }
    return normalize(vec3<f32>(nx, ny, z));
}

fn pre_basis(n: vec3<f32>) -> mat2x3<f32> {
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.z) < 0.92);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    return mat2x3<f32>(t, b);
}

fn pre_quad_uv(corner_id: u32) -> vec2<f32> {
    let u = select(-1.0, 1.0, (corner_id & 1u) != 0u);
    let v = select(-1.0, 1.0, (corner_id & 2u) != 0u);
    return vec2<f32>(u, v);
}

struct UnpackedPreSurfel {
    world_pos: vec3<f32>,
    world_normal: vec3<f32>,
    tan_u: vec3<f32>,
    tan_v: vec3<f32>,
    eff_radius: f32,
    rgba_m: vec4<f32>,
    roughness: f32,
    emissive: f32,
    outline_grp: u32,
    mat_kind_u: u32,
};

fn unpack_pre_surfel(pid: u32) -> UnpackedPreSurfel {
    let rec = s_pretransformed_in[pid];
    let world_pos = rec.pos_radius.xyz;
    let radius_u = rec.pos_radius.w;

    let rgba_m = unpack4x8unorm(rec.packed_meta.x);
    let n = pre_oct_decode(rec.packed_meta.y & 255u, (rec.packed_meta.y >> 8u) & 255u);
    let roughness = f32((rec.packed_meta.y >> 16u) & 255u) / 255.0;
    let emissive = f32((rec.packed_meta.y >> 24u) & 255u) / 255.0;

    let ang = ((f32(rec.packed_meta.z & 65535u) / 65535.0) - 0.5) * 6.2831853;
    let ratio_v = 0.25 + (f32((rec.packed_meta.z >> 16u) & 65535u) / 65535.0) * 3.75;
    let radius_v = radius_u * ratio_v;
    let basis = pre_basis(n);
    let ca = cos(ang);
    let sa = sin(ang);
    let tan_u = (basis[0] * ca + basis[1] * sa) * radius_u;
    let tan_v = (-basis[0] * sa + basis[1] * ca) * radius_v;

    var out: UnpackedPreSurfel;
    out.world_pos = world_pos;
    out.world_normal = n;
    out.tan_u = tan_u;
    out.tan_v = tan_v;
    out.eff_radius = max(radius_u, radius_v);
    out.rgba_m = rgba_m;
    out.roughness = roughness;
    out.emissive = emissive;
    out.outline_grp = rec.packed_meta.w & 65535u;
    out.mat_kind_u = (rec.packed_meta.w >> 16u) & 255u;
    return out;
}

fn pre_ewa_corner_world(
    world_pos: vec3<f32>,
    tan_u: vec3<f32>,
    tan_v: vec3<f32>,
    uv: vec2<f32>,
) -> vec3<f32> {
    let su = tan_u * PRE_EWA_SUPPORT_SCALE;
    let sv = tan_v * PRE_EWA_SUPPORT_SCALE;
    var corner = world_pos + su * uv.x + sv * uv.y;
    let cam_r = normalize(u_cam.cam_right.xyz);
    let cam_u = normalize(u_cam.cam_up.xyz);
    let min_screen_r = u_cam.cam_forward.w * 0.68;
    let proj_u = vec2<f32>(dot(su, cam_r), dot(su, cam_u));
    let proj_v = vec2<f32>(dot(sv, cam_r), dot(sv, cam_u));
    let len_pu = length(proj_u);
    let len_pv = length(proj_v);
    let proj_area = abs(proj_u.x * proj_v.y - proj_u.y * proj_v.x);
    let proj_major = max(len_pu, len_pv);
    let proj_minor = proj_area / max(proj_major, 1e-5);
    if (proj_minor < min_screen_r) {
        let pad = min_screen_r - proj_minor;
        let u_is_major = len_pu >= len_pv;
        let major_2d = select(proj_v, proj_u, u_is_major);
        let m_len = length(major_2d);
        let minor_2d = select(
            vec2<f32>(0.0, 1.0),
            vec2<f32>(-major_2d.y, major_2d.x) / m_len,
            m_len > 1e-5,
        );
        let minor_world = cam_r * minor_2d.x + cam_u * minor_2d.y;
        let pad_coord = select(uv.x, uv.y, u_is_major);
        corner += minor_world * (pad_coord * pad);
    }
    return corner;
}

@vertex
fn vs_surfel_pretransformed(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pid: u32,
) -> PreSurfelVsOut {
    let s = unpack_pre_surfel(pid);
    let uv = pre_quad_uv(corner_id);
    let corner_world = s.world_pos + s.tan_u * uv.x + s.tan_v * uv.y;

    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(corner_world) * clip.w;

    var out: PreSurfelVsOut;
    out.clip_pos = clip;
    out.world_normal = s.world_normal;
    out.albedo_emissive = vec4<f32>(s.rgba_m.rgb, s.emissive);
    out.pbr_meta = vec4<f32>(s.rgba_m.a, s.roughness, f32(s.mat_kind_u) / 16.0, f32(s.outline_grp));
    out.local_uv = uv;
    return out;
}

@fragment
fn fs_surfel_pretransformed(in: PreSurfelVsOut) -> PreSurfelGbufferOutput {
    if (dot(in.local_uv, in.local_uv) > 1.0) {
        discard;
    }
    var n = normalize(in.world_normal);
    let view_dir = normalize(-u_cam.cam_forward.xyz);
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }
    let id_rg = encode_outline_id(u32(round(in.pbr_meta.w)));

    var out: PreSurfelGbufferOutput;
    out.albedo_emissive = in.albedo_emissive;
    out.normal_ao = vec4<f32>(n * 0.5 + 0.5, 0.04 + clamp(in.pbr_meta.x, 0.0, 1.0) * 0.96);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, in.pbr_meta.z, clamp(in.pbr_meta.y, 0.04, 1.0));
    return out;
}

@vertex
fn vs_surfel_pre_ewa_depth(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pid: u32,
) -> PreEwaDepthVsOut {
    let s = unpack_pre_surfel(pid);
    let uv = pre_quad_uv(corner_id);
    let corner_world = pre_ewa_corner_world(s.world_pos, s.tan_u, s.tan_v, uv);
    let cam_f = normalize(u_cam.cam_forward.xyz);
    let eps_world = max(s.eff_radius * 0.56, u_cam.cam_forward.w * 0.30);
    let depth_pos = corner_world + cam_f * eps_world;

    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(depth_pos) * clip.w;

    var out: PreEwaDepthVsOut;
    out.clip_pos = clip;
    out.local_uv = uv;
    out.outline_id_rg = encode_outline_id(s.outline_grp);
    return out;
}

@fragment
fn fs_surfel_pre_ewa_depth(in: PreEwaDepthVsOut) -> @location(0) vec4<f32> {
    if (dot(in.local_uv, in.local_uv) >= 1.0) {
        discard;
    }
    return vec4<f32>(in.outline_id_rg.x, in.outline_id_rg.y, 0.0, 1.0);
}

@vertex
fn vs_surfel_pre_ewa_accum(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pid: u32,
) -> PreEwaAccumVsOut {
    let s = unpack_pre_surfel(pid);
    let uv = pre_quad_uv(corner_id);
    let corner_world = pre_ewa_corner_world(s.world_pos, s.tan_u, s.tan_v, uv);

    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(corner_world) * clip.w;

    let unlit_f = select(0.0, 1.0, s.mat_kind_u >= 10u);
    let outline_f = select(0.0, 1.0, (s.mat_kind_u & 1u) != 0u);

    var out: PreEwaAccumVsOut;
    out.clip_pos = clip;
    out.local_uv = uv;
    out.world_normal = s.world_normal;
    out.albedo_emissive = vec4<f32>(s.rgba_m.rgb, s.emissive);
    out.pbr_flags = vec4<f32>(s.rgba_m.a, s.roughness, unlit_f, outline_f);
    return out;
}

@fragment
fn fs_surfel_pre_ewa_accum(in: PreEwaAccumVsOut) -> PreEwaAccumOut {
    let r2 = dot(in.local_uv, in.local_uv);
    if (r2 >= 1.0) {
        discard;
    }
    let w = exp(-2.6 * r2) * (1.0 - 0.85 * r2);
    let alb_lin = pow(max(in.albedo_emissive.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
    var out: PreEwaAccumOut;
    out.ewa_albedo = vec4<f32>(alb_lin * w, w);
    out.ewa_normal = vec4<f32>(in.world_normal * w, in.albedo_emissive.a * w);
    out.ewa_pbr = in.pbr_flags * w;
    return out;
}
