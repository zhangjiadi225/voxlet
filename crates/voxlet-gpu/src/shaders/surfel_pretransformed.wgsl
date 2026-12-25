// P1 Pre-Transformed Surfel Hexagon Draw Shader (reads 32B output from `cs_surfel_pretransform`)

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

struct PreSurfelGbufferOutput {
    @location(0) albedo_emissive: vec4<f32>,
    @location(1) normal_ao: vec4<f32>,
    @location(2) id_mat: vec4<f32>,
};

fn pre_quad_uv(corner_id: u32) -> vec2<f32> {
    let u = select(-1.0, 1.0, (corner_id & 1u) != 0u);
    let v = select(-1.0, 1.0, (corner_id & 2u) != 0u);
    return vec2<f32>(u, v);
}

fn pre_hex_uv(corner_id: u32) -> vec2<f32> {
    switch (corner_id) {
        case 0u: { return vec2<f32>(-1.154701,  0.0); }
        case 1u: { return vec2<f32>(-0.577350,  1.0); }
        case 2u: { return vec2<f32>(-0.577350, -1.0); }
        case 3u: { return vec2<f32>( 0.577350,  1.0); }
        case 4u: { return vec2<f32>( 0.577350, -1.0); }
        default: { return vec2<f32>( 1.154701,  0.0); }
    }
}

@vertex
fn vs_surfel_pretransformed(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pid: u32,
) -> PreSurfelVsOut {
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

    let use_quad = (rec.packed_meta.w & (1u << 24u)) != 0u;
    let hv = select(pre_hex_uv(corner_id), pre_quad_uv(corner_id), use_quad);
    let u = hv.x;
    let v = hv.y;
    let cam_f = normalize(u_cam.cam_forward.xyz);
    let ndotv = abs(dot(n, -cam_f));
    let cam_r = normalize(u_cam.cam_right.xyz);
    let cam_u = normalize(u_cam.cam_up.xyz);
    let graze = smoothstep(0.24, 0.02, ndotv);
    let off_tan = tan_u * u + tan_v * v;
    let off_bill = (cam_r * u + cam_u * v) * max(radius_u, radius_v) * 0.82;
    let corner_world = world_pos + mix(off_tan, off_bill, graze * 0.26);

    let outline_grp = rec.packed_meta.w & 65535u;
    let mat_kind = f32((rec.packed_meta.w >> 16u) & 255u) / 16.0;

    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(corner_world) * clip.w;

    var out: PreSurfelVsOut;
    out.clip_pos = clip;
    out.world_normal = n;
    out.albedo_emissive = vec4<f32>(rgba_m.rgb, emissive);
    out.pbr_meta = vec4<f32>(rgba_m.a, roughness, mat_kind, f32(outline_grp));
    return out;
}

@fragment
fn fs_surfel_pretransformed(in: PreSurfelVsOut) -> PreSurfelGbufferOutput {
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
