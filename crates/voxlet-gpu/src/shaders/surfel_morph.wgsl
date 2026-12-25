// Dual-Endpoint Full-PBR Surfel <-> Surfel Cross-Form Morph Shader (8B Index Pairs)

struct SurfelMorphUniform {
    src_bounds_min_rscale: vec4<f32>,
    src_bounds_max_lodmul: vec4<f32>,
    dst_bounds_min_rscale: vec4<f32>,
    dst_bounds_max_lodmul: vec4<f32>,
    src_centroid_pad: vec4<f32>,
    dst_centroid_pad: vec4<f32>,
    matrix_meta: vec4<u32>,  // x = src_mat_off, y = src_mat_cnt, z = dst_mat_off, w = dst_mat_cnt
    morph_meta: vec4<u32>,   // x = flags (bit0=src_skin, bit1=dst_skin, bit2=outline), y = outline_group, z = style, w = pair_count
    morph_params: vec4<f32>, // x = blend, y = arc_strength, z = min_px_radius, w = world_per_pixel
};

@group(1) @binding(0) var<uniform> u_smorph: SurfelMorphUniform;
@group(1) @binding(1) var<storage, read> s_msrc_pts: array<vec4<u32>>;
@group(1) @binding(2) var<storage, read> s_msrc_skin: array<vec2<u32>>;
@group(1) @binding(3) var<storage, read> s_mdst_pts: array<vec4<u32>>;
@group(1) @binding(4) var<storage, read> s_mdst_skin: array<vec2<u32>>;
@group(1) @binding(5) var<storage, read> s_mmats: array<vec4<f32>>;
@group(1) @binding(6) var<storage, read> s_mpairs: array<vec2<u32>>;

struct MorphSurfelVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) world_normal: vec3<f32>,
    @location(1) @interpolate(flat) albedo_emissive: vec4<f32>,
    @location(2) @interpolate(flat) pbr_meta: vec4<f32>,
    @location(3) local_uv: vec2<f32>,
};

struct MorphEndpointEval {
    world_pos: vec3<f32>,
    world_normal: vec3<f32>,
    radius: f32,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    emissive: f32,
};

fn sm_hash(n: u32) -> f32 {
    var x = n ^ 0x9e3779b9u;
    x = x * 0x85ebca6bu;
    x = x ^ (x >> 13u);
    x = x * 0xc2b2ae35u;
    x = x ^ (x >> 16u);
    return f32(x & 0x00ffffffu) / f32(0x01000000u);
}

fn sm_oct_decode(ox_u8: u32, oy_u8: u32) -> vec3<f32> {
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

fn sm_basis(n: vec3<f32>) -> mat2x3<f32> {
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.z) < 0.92);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    return mat2x3<f32>(t, b);
}

fn sm_rot_axis(v: vec3<f32>, axis: vec3<f32>, ang: f32) -> vec3<f32> {
    let c = cos(ang);
    let s = sin(ang);
    return v * c + cross(axis, v) * s + axis * dot(axis, v) * (1.0 - c);
}

fn load_morph_mat(mat_idx: u32, base_off: u32) -> array<vec4<f32>, 3> {
    let base = (base_off + mat_idx) * 3u;
    return array<vec4<f32>, 3>(s_mmats[base], s_mmats[base + 1u], s_mmats[base + 2u]);
}

fn eval_morph_endpoint(
    is_dst: bool,
    idx: u32,
    bmin: vec3<f32>,
    bmax: vec3<f32>,
    rscale: f32,
    mat_off: u32,
    mat_cnt: u32,
    skinned: bool,
) -> MorphEndpointEval {
    let w = select(s_msrc_pts[idx], s_mdst_pts[idx], is_dst);
    let qx = f32(w.x & 65535u) / 65535.0;
    let qy = f32((w.x >> 16u) & 65535u) / 65535.0;
    let qz = f32(w.y & 65535u) / 65535.0;
    let qr = f32((w.y >> 16u) & 65535u) / 65535.0;
    let local_pos = mix(bmin, bmax, vec3<f32>(qx, qy, qz));
    let radius = qr * rscale;
    let rgba_m = unpack4x8unorm(w.z);
    let local_norm = sm_oct_decode(w.w & 255u, (w.w >> 8u) & 255u);
    let roughness = f32((w.w >> 16u) & 255u) / 255.0;
    let emissive = f32((w.w >> 24u) & 255u) / 255.0;
    let basis = sm_basis(local_norm);

    var r0 = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    var r1 = vec4<f32>(0.0, 1.0, 0.0, 0.0);
    var r2 = vec4<f32>(0.0, 0.0, 1.0, 0.0);
    let safe_cnt = max(mat_cnt, 1u);
    if (skinned) {
        let sk = select(s_msrc_skin[idx], s_mdst_skin[idx], is_dst);
        let w0 = f32(sk.y & 255u) / 255.0;
        let w1 = f32((sk.y >> 8u) & 255u) / 255.0;
        let w2 = f32((sk.y >> 16u) & 255u) / 255.0;
        let w3 = f32((sk.y >> 24u) & 255u) / 255.0;
        let m0 = load_morph_mat(min(sk.x & 255u, safe_cnt - 1u), mat_off);
        r0 = m0[0] * w0; r1 = m0[1] * w0; r2 = m0[2] * w0;
        if (w1 > 1e-5) {
            let m1 = load_morph_mat(min((sk.x >> 8u) & 255u, safe_cnt - 1u), mat_off);
            r0 += m1[0] * w1; r1 += m1[1] * w1; r2 += m1[2] * w1;
        }
        if (w2 > 1e-5) {
            let m2 = load_morph_mat(min((sk.x >> 16u) & 255u, safe_cnt - 1u), mat_off);
            r0 += m2[0] * w2; r1 += m2[1] * w2; r2 += m2[2] * w2;
        }
        if (w3 > 1e-5) {
            let m3 = load_morph_mat(min((sk.x >> 24u) & 255u, safe_cnt - 1u), mat_off);
            r0 += m3[0] * w3; r1 += m3[1] * w3; r2 += m3[2] * w3;
        }
    } else {
        let m0 = load_morph_mat(0u, mat_off);
        r0 = m0[0]; r1 = m0[1]; r2 = m0[2];
    }

    let p4 = vec4<f32>(local_pos, 1.0);
    let wp = vec3<f32>(dot(r0, p4), dot(r1, p4), dot(r2, p4));
    let tu = vec3<f32>(dot(r0.xyz, basis[0]), dot(r1.xyz, basis[0]), dot(r2.xyz, basis[0])) * radius;
    let tv = vec3<f32>(dot(r0.xyz, basis[1]), dot(r1.xyz, basis[1]), dot(r2.xyz, basis[1])) * radius;
    let det_sign = select(1.0, -1.0, dot(cross(r0.xyz, r1.xyz), r2.xyz) < 0.0);
    let rn = cross(tu, tv) * det_sign;
    let wn = select(
        normalize(vec3<f32>(dot(r0.xyz, local_norm), dot(r1.xyz, local_norm), dot(r2.xyz, local_norm))),
        normalize(rn),
        length(rn) > 1e-6,
    );

    var out: MorphEndpointEval;
    out.world_pos = wp;
    out.world_normal = wn;
    out.radius = max(length(tu), length(tv));
    out.albedo = rgba_m.rgb;
    out.metallic = rgba_m.a;
    out.roughness = roughness;
    out.emissive = emissive;
    return out;
}

@vertex
fn vs_surfel_morph(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pair_id: u32,
) -> MorphSurfelVsOut {
    var empty: MorphSurfelVsOut;
    empty.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    empty.world_normal = vec3<f32>(0.0, 0.0, 1.0);
    empty.albedo_emissive = vec4<f32>(0.0);
    empty.pbr_meta = vec4<f32>(0.0);
    empty.local_uv = vec2<f32>(0.0);

    let pair = s_mpairs[pair_id];
    let src_missing = (pair.x & 0x80000000u) != 0u;
    let dst_missing = (pair.y & 0x80000000u) != 0u;
    let src_idx = pair.x & 0x7fffffffu;
    let dst_idx = pair.y & 0x7fffffffu;

    let t_raw = u_smorph.morph_params.x;
    let t = clamp(t_raw, 0.0, 1.0);
    var life_scale = 1.0;
    if (dst_missing) {
        life_scale = 1.0 - t;
    } else if (src_missing) {
        life_scale = t;
    }
    if (life_scale < 0.04) {
        return empty;
    }

    let src_skinned = (u_smorph.morph_meta.x & 1u) != 0u;
    let dst_skinned = (u_smorph.morph_meta.x & 2u) != 0u;
    let src_s = eval_morph_endpoint(
        false,
        src_idx,
        u_smorph.src_bounds_min_rscale.xyz,
        u_smorph.src_bounds_max_lodmul.xyz,
        u_smorph.src_bounds_min_rscale.w * u_smorph.src_bounds_max_lodmul.w,
        u_smorph.matrix_meta.x,
        u_smorph.matrix_meta.y,
        src_skinned,
    );
    let dst_s = eval_morph_endpoint(
        true,
        dst_idx,
        u_smorph.dst_bounds_min_rscale.xyz,
        u_smorph.dst_bounds_max_lodmul.xyz,
        u_smorph.dst_bounds_min_rscale.w * u_smorph.dst_bounds_max_lodmul.w,
        u_smorph.matrix_meta.z,
        u_smorph.matrix_meta.w,
        dst_skinned,
    );

    let p0 = select(src_s.world_pos, mix(dst_s.world_pos, u_smorph.src_centroid_pad.xyz, 0.72), src_missing);
    let p1 = select(dst_s.world_pos, mix(src_s.world_pos, u_smorph.dst_centroid_pad.xyz, 0.72), dst_missing);
    let delta = p1 - p0;
    let move_len = length(delta);
    let seed = sm_hash(pair_id * 73856093u + 17u);
    let arc_env = sin(t * 3.14159265) * u_smorph.morph_params.y;
    let style = u_smorph.morph_meta.z;

    let cam_r = normalize(u_cam.cam_right.xyz);
    let cam_u = normalize(u_cam.cam_up.xyz);
    let cam_f = normalize(u_cam.cam_forward.xyz);

    var center = mix(p0, p1, t_raw);
    if (style == 1u) {
        let mid = (p0 + p1) * 0.5;
        let rel = center - mid;
        let ang = arc_env * (2.6 + seed * 2.4) * select(-1.0, 1.0, (pair_id & 1u) == 0u);
        center = mid + sm_rot_axis(rel, cam_f, ang) * (1.0 + arc_env * 0.25)
            + cam_f * (arc_env * (seed - 0.5) * 4.5);
    } else if (style == 2u) {
        let h1 = sm_hash(pair_id * 73856093u + 1u) * 2.0 - 1.0;
        let h2 = sm_hash(pair_id * 19349663u + 2u) * 2.0 - 1.0;
        let h3 = sm_hash(pair_id * 83492791u + 3u) * 2.0 - 1.0;
        let bdir = normalize(vec3<f32>(h1, h2, h3) + vec3<f32>(1e-4));
        center = center + bdir * (arc_env * (5.0 + seed * 12.0 + min(move_len * 0.30, 10.0)));
    } else {
        let mr = dot(delta, cam_r);
        let mu = dot(delta, cam_u);
        let swirl = (cam_r * (-mu) + cam_u * mr) * (arc_env * 0.22 * (seed - 0.5));
        center = center + swirl - cam_f * (arc_env * (min(move_len * 0.16, 6.0) + seed * 1.4));
    }

    let n_src = select(src_s.world_normal, dst_s.world_normal, src_missing);
    let n_dst = select(dst_s.world_normal, src_s.world_normal, dst_missing);
    let n_mix = mix(n_src, n_dst, t);
    let n = select(n_src, normalize(n_mix), length(n_mix) > 1e-4);

    let a_src = select(src_s.albedo, dst_s.albedo, src_missing);
    let a_dst = select(dst_s.albedo, src_s.albedo, dst_missing);
    let albedo = mix(a_src, a_dst, t);
    let metallic = mix(
        select(src_s.metallic, dst_s.metallic, src_missing),
        select(dst_s.metallic, src_s.metallic, dst_missing),
        t,
    );
    let roughness = mix(
        select(src_s.roughness, dst_s.roughness, src_missing),
        select(dst_s.roughness, src_s.roughness, dst_missing),
        t,
    );
    let base_em = mix(
        select(src_s.emissive, dst_s.emissive, src_missing),
        select(dst_s.emissive, src_s.emissive, dst_missing),
        t,
    );
    let emissive = clamp(base_em + arc_env * 0.22, 0.0, 1.0);

    let r_base = mix(
        select(src_s.radius, dst_s.radius, src_missing),
        select(dst_s.radius, src_s.radius, dst_missing),
        t,
    );
    if (r_base <= 1e-4) {
        return empty;
    }
    let min_world_r = u_smorph.morph_params.z * u_smorph.morph_params.w;
    let eff_r = max(r_base * life_scale * (1.0 + 0.18 * arc_env), min_world_r * life_scale);

    let basis = sm_basis(n);
    let uv = vec2<f32>(
        select(-1.0, 1.0, (corner_id & 1u) != 0u),
        select(-1.0, 1.0, (corner_id & 2u) != 0u),
    );
    let corner_world = center + (basis[0] * uv.x + basis[1] * uv.y) * eff_r;
    let mat_kind = select(8.0 / 16.0, 9.0 / 16.0, (u_smorph.morph_meta.x & 4u) != 0u);

    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(corner_world) * clip.w;

    var out: MorphSurfelVsOut;
    out.clip_pos = clip;
    out.world_normal = n;
    out.albedo_emissive = vec4<f32>(albedo, emissive);
    out.pbr_meta = vec4<f32>(metallic, roughness, mat_kind, f32(u_smorph.morph_meta.y));
    out.local_uv = uv;
    return out;
}

struct MorphSurfelGbufferOutput {
    @location(0) albedo_emissive: vec4<f32>,
    @location(1) normal_ao: vec4<f32>,
    @location(2) id_mat: vec4<f32>,
};

@fragment
fn fs_surfel_morph(in: MorphSurfelVsOut) -> MorphSurfelGbufferOutput {
    if (dot(in.local_uv, in.local_uv) > 1.0) {
        discard;
    }
    var n = normalize(in.world_normal);
    let view_dir = normalize(-u_cam.cam_forward.xyz);
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }
    let id_rg = encode_outline_id(u32(round(in.pbr_meta.w)));

    var out: MorphSurfelGbufferOutput;
    out.albedo_emissive = in.albedo_emissive;
    out.normal_ao = vec4<f32>(n * 0.5 + 0.5, 0.04 + clamp(in.pbr_meta.x, 0.0, 1.0) * 0.96);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, in.pbr_meta.z, clamp(in.pbr_meta.y, 0.04, 1.0));
    return out;
}
