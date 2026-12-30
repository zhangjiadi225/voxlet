// Hollow Surface Particle Shell (`SurfelAsset`) Main Draw, 2-Pass EWA Splatting, PointList & Compute Pre-Transform Shader
//
// Entry points:
// - `vs_surfel` / `fs_surfel`                 : Vertex-pulled 4-bone LBS skinning (Shatter / Singularity / circular disc)
// - `vs_surfel_point` / `fs_surfel`           : Far-field / collapsed-singularity native PointList (1 vertex/surfel)
// - `vs_surfel_ewa_depth` / `fs_surfel_ewa_depth` : EWA Pass 1 visibility depth pre-pass (+eps_world) + outline ID
// - `vs_surfel_ewa_accum` / `fs_surfel_ewa_accum` : EWA Pass 2 linear Gaussian additive accumulation (Rgba16Float)
// - `cs_surfel_pretransform`                  : Compute pre-transform (evaluates skinning + frustum/backface cull once per surfel)


struct SurfelDrawUniform {
    bounds_min_rscale: vec4<f32>,   // xyz = bounds_min, w = radius_scale
    bounds_max_lodmul: vec4<f32>,   // xyz = bounds_max, w = lod_radius_multiplier
    centroid_extent: vec4<f32>,     // xyz = live world centroid, w = bounds_radius
    meta_counts: vec4<u32>,         // x = matrix_offset, y = matrix_count, z = outline_group, w = flags (bit0=skinned, bit1=ext_joints, bit2=outline, bit3=quad, bit4=double_sided, bit5=unlit, bit6=EWA, bit7=morph, bit8=material_override)
    sample_params: vec4<u32>,       // x = active count, yz = refinement interval, w = ordered output offset or UINT_MAX
    weight_ramp: vec4<f32>,         // verified two-joint smoothstep field or zero
    morph_params: vec4<u32>,        // x = weights_offset, y = target_count, z = point_count, w = 0
    material_override_rgb: vec4<f32>, // xyz = rgb [0..1], w = active
    material_override_pbr: vec4<f32>, // x = metallic, y = roughness, z = emissive, w = 0
    stage_mode: vec4<u32>,          // mode, static offset, width/seed/count, height
    stage_origin: vec4<f32>,        // xyz = origin, w = trail fraction
    stage_direction: vec4<f32>,     // xyz = axis or x = inverse distance, w = flow enabled
    stage_appearance: vec4<f32>,    // progress, emission, flow phase, glow
};

struct PretransformedSurfel {
    pos_radius: vec4<f32>,          // xyz = world_pos, w = longer tangent length
    packed_meta: vec4<u32>,         // x = rgb + metallic, y = oct_norm + rough + emissive, z = shorter tangent coordinates, w = group:16 | material:2 | angle:14
};

struct DrawIndirectArgs {
    vertex_count: u32,
    instance_count: atomic<u32>,
    first_vertex: u32,
    first_instance: u32,
};

@group(1) @binding(0) var<uniform> u_surfel: SurfelDrawUniform;
@group(1) @binding(1) var<storage, read> s_surfel_points: array<vec4<u32>>;
@group(1) @binding(2) var<storage, read> s_surfel_skin: array<vec2<u32>>;
@group(1) @binding(4) var<storage, read> s_surfel_mats: array<vec4<f32>>;
@group(1) @binding(5) var<storage, read_write> s_pretransformed_out: array<PretransformedSurfel>;
@group(1) @binding(6) var<storage, read_write> s_indirect: DrawIndirectArgs;
@group(1) @binding(7) var<storage, read> s_surfel_morph_data: array<u32>;
@group(1) @binding(8) var<storage, read> s_surfel_morph_weights: array<f32>;

var<workgroup> wg_visible_count: atomic<u32>;
var<workgroup> wg_global_base: u32;

struct SurfelVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) world_normal: vec3<f32>,
    @location(1) @interpolate(flat) albedo_emissive: vec4<f32>,
    @location(2) @interpolate(flat) pbr_meta: vec4<f32>, // x = metallic, y = roughness, z = mat_kind/16, w = outline_group
    @location(3) local_uv: vec2<f32>,
};

struct SurfelEwaDepthVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
    @location(1) @interpolate(flat) outline_id_rg: vec2<f32>,
};

struct SurfelEwaAccumVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
    @location(1) @interpolate(flat) world_normal: vec3<f32>,
    @location(2) @interpolate(flat) albedo_emissive: vec4<f32>,
    @location(3) @interpolate(flat) pbr_flags: vec4<f32>, // x = metallic, y = roughness, z = unlit_f, w = outline_f
};

struct SurfelEwaAccumOut {
    @location(0) ewa_albedo: vec4<f32>,
    @location(1) ewa_normal: vec4<f32>,
    @location(2) ewa_pbr: vec4<f32>,
};

struct EvaluatedSurfel {
    world_pos: vec3<f32>,
    world_normal: vec3<f32>,
    tan_u: vec3<f32>,
    tan_v: vec3<f32>,
    radius: f32,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    emissive: f32,
};

fn surfel_hash(n: u32) -> f32 {
    var x = n ^ 0x9e3779b9u;
    x = x * 0x85ebca6bu;
    x = x ^ (x >> 13u);
    x = x * 0xc2b2ae35u;
    x = x ^ (x >> 16u);
    return f32(x & 0x00ffffffu) / f32(0x01000000u);
}

fn surfel_oct_encode(n_in: vec3<f32>) -> vec2<u32> {
    let n = normalize(n_in);
    let l1 = abs(n.x) + abs(n.y) + abs(n.z);
    var ox = n.x / max(l1, 1e-6);
    var oy = n.y / max(l1, 1e-6);
    if (n.z < 0.0) {
        let nx = (1.0 - abs(oy)) * select(-1.0, 1.0, ox >= 0.0);
        let ny = (1.0 - abs(ox)) * select(-1.0, 1.0, oy >= 0.0);
        ox = nx;
        oy = ny;
    }
    let bx = u32(clamp(round((ox * 0.5 + 0.5) * 255.0), 0.0, 255.0));
    let by = u32(clamp(round((oy * 0.5 + 0.5) * 255.0), 0.0, 255.0));
    return vec2<u32>(bx, by);
}

fn surfel_oct_decode(ox_u8: u32, oy_u8: u32) -> vec3<f32> {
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

fn build_orthonormal_basis(n: vec3<f32>) -> mat2x3<f32> {
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.z) < 0.92);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    return mat2x3<f32>(t, b);
}

fn load_affine_rows(mat_idx: u32, mats_base: u32) -> array<vec4<f32>, 3> {
    let base = (mats_base + mat_idx) * 3u;
    return array<vec4<f32>, 3>(
        s_surfel_mats[base],
        s_surfel_mats[base + 1u],
        s_surfel_mats[base + 2u],
    );
}

fn apply_affine_pos(rows: array<vec4<f32>, 3>, p: vec3<f32>) -> vec3<f32> {
    let p4 = vec4<f32>(p, 1.0);
    return vec3<f32>(dot(rows[0], p4), dot(rows[1], p4), dot(rows[2], p4));
}

fn apply_affine_vec(rows: array<vec4<f32>, 3>, v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(rows[0].xyz, v), dot(rows[1].xyz, v), dot(rows[2].xyz, v));
}

fn rotate_around_axis(v: vec3<f32>, axis: vec3<f32>, ang: f32) -> vec3<f32> {
    let c = cos(ang);
    let s = sin(ang);
    return v * c + cross(axis, v) * s + axis * dot(axis, v) * (1.0 - c);
}

fn stage_path_point(offset: u32) -> vec4<f32> {
    return vec4<f32>(
        s_surfel_morph_weights[offset], s_surfel_morph_weights[offset + 1u],
        s_surfel_morph_weights[offset + 2u], s_surfel_morph_weights[offset + 3u]
    );
}

// Bind-space coordinates and packed ID are stable across skinning, camera
// changes and LOD refinement. Cutouts affect depth and color identically.
fn stage_rank(p: vec3<f32>, uv: vec2<f32>, pid: u32) -> f32 {
    let spec = u_surfel.stage_mode;
    let v = u_surfel.stage_direction.xyz;
    let d = p - u_surfel.stage_origin.xyz;
    switch spec.x {
        case 2u: { return clamp(dot(d, v), 0.0, 1.0); }
        case 3u: { return min(length(d) * v.x, 1.0); }
        case 4u: { return surfel_hash(pid ^ spec.z); }
        case 5u: {
            let xy = min(vec2<u32>(uv * vec2<f32>(spec.zw)), spec.zw - vec2<u32>(1u));
            return s_surfel_morph_weights[spec.y + xy.y * spec.z + xy.x];
        }
        case 6u: {
            var a = stage_path_point(spec.y);
            var best = 3.402823e+38;
            var arc = 0.0;
            for (var i = 1u; i < spec.z; i++) {
                let b = stage_path_point(spec.y + i * 4u);
                let axis = b.xyz - a.xyz;
                let t = clamp(dot(p - a.xyz, axis) / dot(axis, axis), 0.0, 1.0);
                let delta = p - (a.xyz + axis * t);
                let distance_sq = dot(delta, delta);
                if (distance_sq < best) {
                    best = distance_sq;
                    arc = mix(a.w, b.w, t);
                }
                a = b;
            }
            return min(arc * v.x, 1.0);
        }
        default: { return uv.x; }
    }
}

// Sampling::point divides in f32 and rounds to the nearest source ID. Metal
// may approximate division by a reciprocal, which can select a different
// particle at a half-integer. Use the quotient only to locate that boundary.
fn actor_skip(lane: u32, skipped: u32, lanes: u32) -> u32 {
    let twice = f32(2u * lane + 1u) * f32(skipped);
    let whole = u32(twice / (2.0 * f32(lanes)));
    let boundary = whole * 2u + 1u;
    // The CPU quotient rounds up to the boundary from half an f32 ULP
    // below it. Scaling that tolerance by the divisor gives an integer test.
    let tolerance = lanes >> (24u - firstLeadingBit(boundary));
    // The products can exceed 32 bits. Their difference is bounded by a
    // few lane counts (at most 65,536 each), so compare the low words.
    let parts = modf(twice * (1.0 / 65536.0));
    let low = (u32(parts.whole) << 16u) | u32(parts.fract * 65536.0);
    let distance = bitcast<i32>(low - boundary * lanes + tolerance);
    return whole + select(0u, 1u, distance >= 0);
}

fn eval_surfel_source(lane: u32, actor: bool) -> EvaluatedSurfel {
    // Match Sampling::point on the CPU. Point, skin and tangent data must
    // all refer to the original packed ID, including on the compute path.
    let count = u_surfel.sample_params.x;
    let base = u_surfel.sample_params.y;
    let end = u_surfel.sample_params.z;
    var pid = lane;
    if (lane >= base && count < end) {
        let skipped = end - count;
        if actor {
            pid = lane + min(actor_skip(lane - base, skipped, count - base), skipped);
        } else {
            let skip = (f32(lane - base) + 0.5) * f32(skipped) / f32(count - base);
            pid = lane + min(u32(skip + 0.5), skipped);
        }
    }
    let w = s_surfel_points[pid];
    let qx = f32(w.x & 65535u) / 65535.0;
    let qy = f32((w.x >> 16u) & 65535u) / 65535.0;
    let qz = f32(w.y & 65535u) / 65535.0;
    let qr = f32((w.y >> 16u) & 65535u) / 65535.0;

    let bmin = u_surfel.bounds_min_rscale.xyz;
    let bmax = u_surfel.bounds_max_lodmul.xyz;
    var local_pos = mix(bmin, bmax, vec3<f32>(qx, qy, qz));
    // Actor samples use the unpack_point / sample_world order of operations:
    // apply the LOD multiplier after differentiating the posed disc.
    if actor { local_pos = bmin + vec3f(qx, qy, qz) * (bmax - bmin); }
    let lod = select(u_surfel.bounds_max_lodmul.w, 1.0, actor);
    var base_radius = qr * u_surfel.bounds_min_rscale.w * lod;
    let appearance = u_surfel.stage_appearance;
    var rank = 0.0;
    if (u_surfel.stage_mode.x != 0u) {
        rank = stage_rank(local_pos, vec2<f32>(qx, 1.0 - qz), pid);
        if (appearance.x <= 0.0 || rank > appearance.x) {
            return EvaluatedSurfel();
        }
    }

    let rgba_m = unpack4x8unorm(w.z);
    var albedo = rgba_m.rgb;
    var metallic = rgba_m.a;
    var local_norm = surfel_oct_decode(w.w & 255u, (w.w >> 8u) & 255u);
    var roughness = f32((w.w >> 16u) & 255u) / 255.0;
    var emissive = f32((w.w >> 24u) & 255u) / 255.0;

    // Sparse morph target evaluation (I1–J1): MUST run once in local space BEFORE skinning.
    if ((u_surfel.meta_counts.w & 128u) != 0u && u_surfel.morph_params.y > 0u) {
        let header_idx = pid * 2u;
        let d_start = s_surfel_morph_data[header_idx];
        let d_count = s_surfel_morph_data[header_idx + 1u];
        let w_base = u_surfel.morph_params.x;
        let w_count = u_surfel.morph_params.y;
        var acc_n = local_norm;
        for (var i = 0u; i < d_count; i = i + 1u) {
            let rec = d_start + i * 8u;
            let t_idx = s_surfel_morph_data[rec];
            if (t_idx < w_count) {
                let wt = clamp(s_surfel_morph_weights[w_base + t_idx], 0.0, 1.0);
                if (wt > select(0.0, 1e-6, actor)) {
                    let dx = bitcast<f32>(s_surfel_morph_data[rec + 1u]);
                    let dy = bitcast<f32>(s_surfel_morph_data[rec + 2u]);
                    let dz = bitcast<f32>(s_surfel_morph_data[rec + 3u]);
                    let dnx = bitcast<f32>(s_surfel_morph_data[rec + 4u]);
                    let dny = bitcast<f32>(s_surfel_morph_data[rec + 5u]);
                    let dnz = bitcast<f32>(s_surfel_morph_data[rec + 6u]);
                    let dr = bitcast<f32>(s_surfel_morph_data[rec + 7u]);
                    local_pos += vec3<f32>(dx, dy, dz) * wt;
                    acc_n += vec3<f32>(dnx, dny, dnz) * wt;
                    base_radius += dr * wt * lod;
                }
            }
        }
        base_radius = max(base_radius, 1e-4 * lod);
        if (length(acc_n) > 1e-5) {
            local_norm = normalize(acc_n);
        }
    }

    // Discrete StepHold material override (J3): applied before Shatter/Implode effects.
    if ((u_surfel.meta_counts.w & 256u) != 0u) {
        albedo = u_surfel.material_override_rgb.xyz;
        metallic = u_surfel.material_override_pbr.x;
        roughness = u_surfel.material_override_pbr.y;
        emissive = u_surfel.material_override_pbr.z;
    }

    // Dense discs overlap. Dropping a random half can still leave a solid
    // silhouette. Grow each surviving disc from its own threshold instead.
    if (u_surfel.stage_mode.x == 4u && appearance.x < 1.0) {
        base_radius *= smoothstep(rank, 1.0, appearance.x);
    }

    if (u_surfel.stage_mode.x != 0u && u_cam.surface_options.x < 0.5) {
        // The luminous edge follows the same progress coordinate as the cut,
        // so it can be scrubbed backwards without retaining frame history.
        let trail = max(u_surfel.stage_origin.w, 0.01);
        let edge = 1.0 - smoothstep(0.0, trail, appearance.x - rank);
        var sheen = 0.0;
        if (u_surfel.stage_direction.w > 0.0) {
            let wave = 0.5 + 0.5 * cos(6.2831853 * (rank * 3.0 - appearance.z));
            sheen = 0.32 * wave * wave * wave;
        }
        let glow = appearance.w * edge + sheen;
        albedo = mix(albedo, vec3<f32>(1.0), clamp(0.36 * glow, 0.0, 1.0));
        emissive = clamp(emissive + appearance.y + glow, 0.0, 1.0);
    }

    let basis = build_orthonormal_basis(local_norm);
    let local_t = basis[0];
    let local_b = basis[1];

    let is_skinned = (u_surfel.meta_counts.w & 1u) != 0u && u_surfel.meta_counts.y > 0u;
    let use_ext = (u_surfel.meta_counts.w & 2u) != 0u;
    let mat_off = u_surfel.meta_counts.x;
    let mat_cnt = max(u_surfel.meta_counts.y, 1u);

    var r0 = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    var r1 = vec4<f32>(0.0, 1.0, 0.0, 0.0);
    var r2 = vec4<f32>(0.0, 0.0, 1.0, 0.0);

    var joint_delta = vec3<f32>(0.0);
    var gradient = vec3<f32>(0.0);
    if (is_skinned) {
        let sk = s_surfel_skin[pid];
        let w_u = sk.y;
        let w0 = f32(w_u & 255u) / 255.0;
        let w1 = f32((w_u >> 8u) & 255u) / 255.0;
        let w2 = f32((w_u >> 16u) & 255u) / 255.0;
        let w3 = f32((w_u >> 24u) & 255u) / 255.0;

        var j0 = sk.x & 255u;
        var j1 = (sk.x >> 8u) & 255u;
        var j2 = (sk.x >> 16u) & 255u;
        var j3 = (sk.x >> 24u) & 255u;
        if (use_ext) {
            let ej = s_surfel_skin[u_surfel.morph_params.z + pid];
            j0 = ej.x & 65535u;
            j1 = (ej.x >> 16u) & 65535u;
            j2 = ej.y & 65535u;
            j3 = (ej.y >> 16u) & 65535u;
        }

        let m0 = load_affine_rows(min(j0, mat_cnt - 1u), mat_off);
        r0 = m0[0] * w0;
        r1 = m0[1] * w0;
        r2 = m0[2] * w0;
        if (w1 > 1e-5) {
            let m1 = load_affine_rows(min(j1, mat_cnt - 1u), mat_off);
            if (w0 > 0.0 && any(u_surfel.weight_ramp.xyz != vec3<f32>(0.0))) {
                let t = clamp(dot(u_surfel.weight_ramp, vec4<f32>(local_pos, 1.0)), 0.0, 1.0);
                gradient = u_surfel.weight_ramp.xyz * (6.0 * t * (1.0 - t));
                joint_delta = apply_affine_pos(m1, local_pos) - apply_affine_pos(m0, local_pos);
            }
            r0 += m1[0] * w1;
            r1 += m1[1] * w1;
            r2 += m1[2] * w1;
        }
        if (w2 > 1e-5) {
            let m2 = load_affine_rows(min(j2, mat_cnt - 1u), mat_off);
            r0 += m2[0] * w2;
            r1 += m2[1] * w2;
            r2 += m2[2] * w2;
        }
        if (w3 > 1e-5) {
            let m3 = load_affine_rows(min(j3, mat_cnt - 1u), mat_off);
            r0 += m3[0] * w3;
            r1 += m3[1] * w3;
            r2 += m3[2] * w3;
        }
    } else {
        let m0 = load_affine_rows(0u, mat_off);
        r0 = m0[0];
        r1 = m0[1];
        r2 = m0[2];
    }

    let rows = array<vec4<f32>, 3>(r0, r1, r2);
    var world_pos = apply_affine_pos(rows, local_pos);
    // Differentiate the varying joint weight as well as both affine
    // transforms. A constant weight rotates a disc but misses the bend.
    var tan_u = (apply_affine_vec(rows, local_t) + joint_delta * dot(gradient, local_t)) * base_radius;
    var tan_v = (apply_affine_vec(rows, local_b) + joint_delta * dot(gradient, local_b)) * base_radius;
    // Correct outward normal handedness on mirrored negative-scale bones (det(M) < 0).
    let det_sign = select(1.0, -1.0, dot(cross(r0.xyz, r1.xyz), r2.xyz) < 0.0);
    let raw_n = cross(tan_u, tan_v) * det_sign;
    var world_normal = select(normalize(apply_affine_vec(rows, local_norm)), normalize(raw_n), length(raw_n) > 1e-6);

    let raw_len_u = length(tan_u);
    let raw_len_v = length(tan_v);
    // Keep all lanes, including backfaces and zero-scale bones. The original
    // projected bounds and source addresses define each particle trajectory.
    if actor {
        var particle: EvaluatedSurfel;
        particle.world_pos = world_pos;
        particle.radius = max(raw_len_u, raw_len_v) * u_surfel.bounds_max_lodmul.w;
        particle.albedo = albedo;
        return particle;
    }
    if (raw_len_u < 1e-4 || raw_len_v < 1e-4) {
        // Scale-zero visibility-toggled bone (inactive expression swap or stowed prop): cull cleanly.
        var hidden: EvaluatedSurfel;
        hidden.world_pos = world_pos;
        hidden.world_normal = vec3<f32>(0.0, 0.0, 1.0);
        hidden.tan_u = vec3<f32>(0.0);
        hidden.tan_v = vec3<f32>(0.0);
        hidden.radius = 0.0;
        hidden.albedo = vec3<f32>(0.0);
        hidden.metallic = 0.0;
        hidden.roughness = 1.0;
        hidden.emissive = 0.0;
        return hidden;
    }

    let use_ewa = (u_surfel.meta_counts.w & 64u) != 0u;
    let min_world_r = max(u_cam.cam_forward.w, 1e-4) * select(0.72, 0.58, use_ewa);
    if (raw_len_u < min_world_r) {
        tan_u = tan_u * (min_world_r / raw_len_u);
    }
    if (raw_len_v < min_world_r) {
        tan_v = tan_v * (min_world_r / raw_len_v);
    }
    var eff_radius = max(length(tan_u), length(tan_v));

    var out_albedo = albedo;
    var out_emissive = emissive;

    // Unified zero-resampling GPU Shatter (mode=0) & Singularity/Implode (mode=1) preserving PBR.
    let shatter_t = clamp(u_cam.effect_params.x, 0.0, 1.25);
    if (shatter_t > 0.001) {
        let phase = u_cam.effect_params.y;
        let is_implode = u_cam.effect_params.w > 0.5;
        let centroid = u_surfel.centroid_extent.xyz;
        let extent = max(u_surfel.centroid_extent.w, 8.0);
        let r1 = surfel_hash(pid * 73856093u + 1u);
        let r2 = surfel_hash(pid * 19349663u + 2u);
        let r3 = surfel_hash(pid * 83492791u + 3u);
        let rel = world_pos - centroid;
        let r_len = length(rel);

        if (is_implode) {
            let norm_dist = clamp(r_len / extent, 0.0, 1.5);
            let outer_delay = clamp(1.0 - norm_dist * 0.72, 0.0, 1.0) * 0.25 + r3 * 0.08;
            let lt = clamp(shatter_t * 1.18 - outer_delay * 0.25, 0.0, 1.0);
            let r_scale = pow(max(1.0 - lt, 0.0), 1.45);
            let cam_f = normalize(u_cam.cam_forward.xyz);
            let twist = lt * (4.2 + r1 * 2.4) + phase * 1.4 * lt * (1.0 - lt);
            let spun = rotate_around_axis(rel, cam_f, twist) * r_scale;
            world_pos = centroid + spun + cam_f * (sin(lt * 3.14159265) * (r2 - 0.5) * extent * 0.18 * (1.0 - lt));

            let spin_sz = 1.0 - 0.55 * pow(lt, 2.0);
            tan_u = rotate_around_axis(tan_u, cam_f, twist) * spin_sz;
            tan_v = rotate_around_axis(tan_v, cam_f, twist) * spin_sz;
            world_normal = normalize(rotate_around_axis(world_normal, cam_f, twist));
            let t_glow = pow(lt, 2.2);
            out_albedo = mix(out_albedo, vec3<f32>(0.24, 0.52, 1.0), t_glow * 0.85);
            out_emissive = clamp(out_emissive + pow(lt, 1.5) * 0.92, 0.0, 1.0);
            eff_radius = max(length(tan_u), length(tan_v));
        } else {
            let norm_dist = clamp(r_len / extent, 0.0, 1.5);
            let delay = clamp(1.0 - norm_dist * 0.65, 0.0, 1.0) * 0.30 + r3 * 0.14;
            let lt = clamp(shatter_t * 1.24 - delay * 0.24, 0.0, 1.0);
            let jitter = normalize(vec3<f32>(r1 - 0.5, r2 - 0.5, r3 - 0.5) + vec3<f32>(1e-4));
            let rad_dir = select(jitter, rel / max(r_len, 1e-4), r_len > 1e-3);
            let burst_dir = normalize(rad_dir * 0.72 + jitter * 0.45);
            let dist = extent * (0.55 + r1 * 0.95);
            let swirl_ang = phase * (1.5 + r2 * 1.6) * lt;
            let swirl_off = vec3<f32>(cos(swirl_ang + r3 * 6.28318), sin(swirl_ang + r3 * 6.28318), 0.0)
                * (extent * 0.08 * lt);
            let pop_z = extent * (0.34 * lt * (1.0 - lt * 0.82) - 0.20 * lt * lt);
            world_pos = world_pos + burst_dir * (dist * lt) + swirl_off + vec3<f32>(0.0, 0.0, pop_z);

            let floor_z = u_cam.effect_params.z + 0.35;
            if (world_pos.z < floor_z) {
                world_pos.z = floor_z + abs(floor_z - world_pos.z) * 0.45;
            }

            let tumble = lt * (3.5 + r2 * 4.5);
            tan_u = rotate_around_axis(tan_u, jitter, tumble);
            tan_v = rotate_around_axis(tan_v, jitter, tumble);
            world_normal = normalize(rotate_around_axis(world_normal, jitter, tumble));
            out_emissive = clamp(out_emissive + 0.18 * sin(lt * 3.14159265), 0.0, 1.0);
            eff_radius = max(length(tan_u), length(tan_v));
        }
    }

    var res: EvaluatedSurfel;
    res.world_pos = world_pos;
    res.world_normal = world_normal;
    res.tan_u = tan_u;
    res.tan_v = tan_v;
    res.radius = eff_radius;
    res.albedo = out_albedo;
    res.metallic = metallic;
    res.roughness = roughness;
    res.emissive = out_emissive;
    return res;
}

struct SurfelGbufferOutput {
    @location(0) albedo_emissive: vec4<f32>,
    @location(1) normal_ao: vec4<f32>,
    @location(2) id_mat: vec4<f32>,
};

fn surfel_quad_uv(corner_id: u32) -> vec2<f32> {
    let u = select(-1.0, 1.0, (corner_id & 1u) != 0u);
    let v = select(-1.0, 1.0, (corner_id & 2u) != 0u);
    return vec2<f32>(u, v);
}

fn surfel_mat_kind_u(flags: u32) -> u32 {
    let has_outline = (flags & 4u) != 0u;
    let is_unlit = (flags & 32u) != 0u;
    return select(select(8u, 9u, has_outline), select(10u, 11u, has_outline), is_unlit);
}

@vertex
fn vs_surfel(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pid: u32,
) -> SurfelVsOut {
    let s = eval_surfel_core(pid);
    let cam_f = normalize(u_cam.cam_forward.xyz);
    let ndotv_signed = dot(s.world_normal, -cam_f);
    let shatter_t = u_cam.effect_params.x;
    let is_double_sided = (u_surfel.meta_counts.w & 16u) != 0u;

    // Backface-cull intact closed-shell surfels and cull scale-zero hidden bones in vertex stage.
    if (s.radius <= 1e-5 || (shatter_t <= 0.001 && !is_double_sided && ndotv_signed < -0.18)) {
        var culled: SurfelVsOut;
        culled.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        culled.world_normal = s.world_normal;
        culled.albedo_emissive = vec4<f32>(0.0);
        culled.pbr_meta = vec4<f32>(0.0);
        culled.local_uv = vec2<f32>(2.0);
        return culled;
    }

    let uv = surfel_quad_uv(corner_id);
    let corner_world = s.world_pos + s.tan_u * uv.x + s.tan_v * uv.y;
    let mat_kind = f32(surfel_mat_kind_u(u_surfel.meta_counts.w)) / 16.0;

    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(corner_world) * clip.w;

    var out: SurfelVsOut;
    out.clip_pos = clip;
    out.world_normal = s.world_normal;
    out.albedo_emissive = vec4<f32>(s.albedo, s.emissive);
    out.pbr_meta = vec4<f32>(s.metallic, s.roughness, mat_kind, f32(u_surfel.meta_counts.z));
    out.local_uv = uv;
    return out;
}

@vertex
fn vs_surfel_point(@builtin(vertex_index) pid: u32) -> SurfelVsOut {
    let s = eval_surfel_core(pid);
    let cam_f = normalize(u_cam.cam_forward.xyz);
    let is_double_sided = (u_surfel.meta_counts.w & 16u) != 0u;
    if (s.radius <= 1e-5 || (u_cam.effect_params.x <= 0.001 && !is_double_sided && dot(s.world_normal, -cam_f) < -0.18)) {
        var culled: SurfelVsOut;
        culled.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        culled.world_normal = s.world_normal;
        culled.albedo_emissive = vec4<f32>(0.0);
        culled.pbr_meta = vec4<f32>(0.0);
        culled.local_uv = vec2<f32>(2.0);
        return culled;
    }
    let mat_kind = f32(surfel_mat_kind_u(u_surfel.meta_counts.w)) / 16.0;
    var clip = u_cam.view_proj * vec4<f32>(s.world_pos, 1.0);
    clip.z = compute_ortho_depth(s.world_pos) * clip.w;
    var out: SurfelVsOut;
    out.clip_pos = clip;
    out.world_normal = s.world_normal;
    out.albedo_emissive = vec4<f32>(s.albedo, s.emissive);
    out.pbr_meta = vec4<f32>(s.metallic, s.roughness, mat_kind, f32(u_surfel.meta_counts.z));
    out.local_uv = vec2<f32>(0.0);
    return out;
}

@fragment
fn fs_surfel(in: SurfelVsOut) -> SurfelGbufferOutput {
    if (dot(in.local_uv, in.local_uv) > 1.0) {
        discard;
    }
    var n = normalize(in.world_normal);
    let view_dir = normalize(-u_cam.cam_forward.xyz);
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }
    let id_rg = encode_outline_id(u32(round(in.pbr_meta.w)));

    var out: SurfelGbufferOutput;
    out.albedo_emissive = in.albedo_emissive;
    out.normal_ao = vec4<f32>(n * 0.5 + 0.5, 0.04 + clamp(in.pbr_meta.x, 0.0, 1.0) * 0.96);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, in.pbr_meta.z, clamp(in.pbr_meta.y, 0.04, 1.0));
    return out;
}

@vertex
fn vs_surfel_ewa_depth(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pid: u32,
) -> SurfelEwaDepthVsOut {
    let s = eval_surfel_core(pid);
    let cam_f = normalize(u_cam.cam_forward.xyz);
    let is_double_sided = (u_surfel.meta_counts.w & 16u) != 0u;
    if (s.radius <= 1e-5 || (!is_double_sided && dot(s.world_normal, -cam_f) < -0.18)) {
        var culled: SurfelEwaDepthVsOut;
        culled.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        culled.local_uv = vec2<f32>(2.0);
        culled.outline_id_rg = vec2<f32>(0.0);
        return culled;
    }

    let uv = surfel_quad_uv(corner_id);
    let corner_world = ewa_corner_world(s.world_pos, s.tan_u, s.tan_v, uv);
    let eps_world = max(s.radius * 0.56, u_cam.cam_forward.w * 0.30);
    let depth_pos = corner_world + cam_f * eps_world;

    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(depth_pos) * clip.w;

    var out: SurfelEwaDepthVsOut;
    out.clip_pos = clip;
    out.local_uv = uv;
    out.outline_id_rg = encode_outline_id(u_surfel.meta_counts.z);
    return out;
}

@fragment
fn fs_surfel_ewa_depth(in: SurfelEwaDepthVsOut) -> @location(0) vec4<f32> {
    if (dot(in.local_uv, in.local_uv) >= 1.0) {
        discard;
    }
    return vec4<f32>(in.outline_id_rg.x, in.outline_id_rg.y, 0.0, 1.0);
}

@vertex
fn vs_surfel_ewa_accum(
    @builtin(vertex_index) corner_id: u32,
    @builtin(instance_index) pid: u32,
) -> SurfelEwaAccumVsOut {
    let s = eval_surfel_core(pid);
    let cam_f = normalize(u_cam.cam_forward.xyz);
    let ndotv_signed = dot(s.world_normal, -cam_f);
    let is_double_sided = (u_surfel.meta_counts.w & 16u) != 0u;
    if (s.radius <= 1e-5 || (!is_double_sided && ndotv_signed < -0.18)) {
        var culled: SurfelEwaAccumVsOut;
        culled.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        culled.local_uv = vec2<f32>(2.0);
        culled.world_normal = vec3<f32>(0.0, 0.0, 1.0);
        culled.albedo_emissive = vec4<f32>(0.0);
        culled.pbr_flags = vec4<f32>(0.0);
        return culled;
    }

    let world_n = select(s.world_normal, -s.world_normal, is_double_sided && ndotv_signed < 0.0);
    let uv = surfel_quad_uv(corner_id);
    let corner_world = ewa_corner_world(s.world_pos, s.tan_u, s.tan_v, uv);
    var clip = u_cam.view_proj * vec4<f32>(corner_world, 1.0);
    clip.z = compute_ortho_depth(corner_world) * clip.w;

    let unlit_f = select(0.0, 1.0, (u_surfel.meta_counts.w & 32u) != 0u);
    let outline_f = select(0.0, 1.0, (u_surfel.meta_counts.w & 4u) != 0u);

    var out: SurfelEwaAccumVsOut;
    out.clip_pos = clip;
    out.local_uv = uv;
    out.world_normal = world_n;
    out.albedo_emissive = vec4<f32>(s.albedo, s.emissive);
    out.pbr_flags = vec4<f32>(s.metallic, s.roughness, unlit_f, outline_f);
    return out;
}

@fragment
fn fs_surfel_ewa_accum(in: SurfelEwaAccumVsOut) -> SurfelEwaAccumOut {
    let r2 = dot(in.local_uv, in.local_uv);
    if (r2 >= 1.0) {
        discard;
    }
    let w = exp(-2.6 * r2) * (1.0 - 0.85 * r2);
    let alb_lin = pow(max(in.albedo_emissive.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
    var out: SurfelEwaAccumOut;
    out.ewa_albedo = vec4<f32>(alb_lin * w, w);
    out.ewa_normal = vec4<f32>(in.world_normal * w, in.albedo_emissive.a * w);
    out.ewa_pbr = in.pbr_flags * w;
    return out;
}

fn eval_surfel_core(lane: u32) -> EvaluatedSurfel {
    return eval_surfel_source(lane, false);
}

@compute @workgroup_size(128)
fn cs_actor_surface(@builtin(global_invocation_id) gid: vec3u) {
    if gid.x >= u_surfel.sample_params.x { return; }
    let s = eval_surfel_source(gid.x, true);
    let color = pack4x8unorm(vec4f(s.albedo, 1.));
    s_pretransformed_out[u_surfel.sample_params.w + gid.x] = PretransformedSurfel(
        vec4f(s.world_pos, s.radius * 1.45), vec4u(color, gid.x, 0u, 0u));
}

@compute @workgroup_size(128)
fn cs_surfel_pretransform(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    if (lid.x == 0u) {
        atomicStore(&wg_visible_count, 0u);
    }
    workgroupBarrier();

    let pid = gid.x;
    let active_cnt = u_surfel.sample_params.x;
    var visible = false;
    var rec: PretransformedSurfel;

    if (pid < active_cnt) {
        let s = eval_surfel_core(pid);
        let cam_f = normalize(u_cam.cam_forward.xyz);
        let shatter_t = u_cam.effect_params.x;
        let is_double_sided = (u_surfel.meta_counts.w & 16u) != 0u;
        let ndotv_signed = dot(s.world_normal, -cam_f);
        let front_ok = (s.radius > 1e-5) && ((shatter_t > 0.001) || is_double_sided || (ndotv_signed >= -0.18));
        if (front_ok) {
            let clip_c = u_cam.view_proj * vec4<f32>(s.world_pos, 1.0);
            let inv_w = 1.0 / max(abs(clip_c.w), 1e-5);
            let ndc_xy = clip_c.xy * inv_w;
            let lin_d = compute_ortho_depth_raw(s.world_pos);
            let margin = 1.08 + (s.radius * EWA_SUPPORT_SCALE / max(u_cam.cam_up.w, 1.0)) * 2.0;
            if (abs(ndc_xy.x) <= margin && abs(ndc_xy.y) <= margin && lin_d >= 0.0 && lin_d <= 1.0) {
                visible = true;
                let wn = select(
                    s.world_normal,
                    -s.world_normal,
                    (is_double_sided || shatter_t > 0.001) && ndotv_signed < 0.0,
                );
                let r_u = u32(clamp(round(s.albedo.r * 255.0), 0.0, 255.0));
                let g_u = u32(clamp(round(s.albedo.g * 255.0), 0.0, 255.0));
                let b_u = u32(clamp(round(s.albedo.b * 255.0), 0.0, 255.0));
                let m_u = u32(clamp(round(s.metallic * 255.0), 0.0, 255.0));
                let oct = surfel_oct_encode(wn);
                let ro_u = u32(clamp(round(s.roughness * 255.0), 0.0, 255.0));
                let em_u = u32(clamp(round(s.emissive * 255.0), 0.0, 255.0));

                // The image of a unit disc is unchanged by exchanging U and V.
                // Retain the shorter tangent's parallel component (shear) as
                // well as its perpendicular one. Both ratios fit in [-1, 1].
                let swap = dot(s.tan_u, s.tan_u) < dot(s.tan_v, s.tan_v);
                let major = select(s.tan_u, s.tan_v, swap) / s.radius;
                let minor = select(s.tan_v, s.tan_u, swap) / s.radius;
                let coords = vec2<f32>(dot(minor, major), dot(minor, cross(wn, major)));
                // Use the decoder's normal to choose the same basis at the pole.
                let basis = build_orthonormal_basis(surfel_oct_decode(oct.x, oct.y));
                let ang = atan2(dot(major, basis[1]), dot(major, basis[0]));
                let angle = u32(clamp(round((ang / 6.2831853 + 0.5) * 16383.0), 0.0, 16383.0));
                let material = surfel_mat_kind_u(u_surfel.meta_counts.w) - 8u;

                rec.pos_radius = vec4<f32>(s.world_pos, s.radius);
                rec.packed_meta = vec4<u32>(
                    r_u | (g_u << 8u) | (b_u << 16u) | (m_u << 24u),
                    oct.x | (oct.y << 8u) | (ro_u << 16u) | (em_u << 24u),
                    pack2x16float(coords),
                    (u_surfel.meta_counts.z & 65535u) | (material << 16u) | (angle << 18u),
                );
            }
        }
    }

    // Stable review order prevents workgroup scheduling from changing
    // unrelated floating-point blends. A culled lane writes a zero-area
    // quad, so no prior frame's record can enter this pass.
    let output_offset = u_surfel.sample_params.w;
    if (output_offset != 0xffffffffu) {
        if (pid < active_cnt) {
            s_pretransformed_out[output_offset + pid] = rec;
        }
        return;
    }

    var local_idx = 0u;
    if (visible) {
        local_idx = atomicAdd(&wg_visible_count, 1u);
    }
    workgroupBarrier();

    if (lid.x == 0u) {
        let cnt = atomicLoad(&wg_visible_count);
        if (cnt > 0u) {
            wg_global_base = atomicAdd(&s_indirect.instance_count, cnt);
        }
    }
    workgroupBarrier();

    if (visible) {
        s_pretransformed_out[wg_global_base + local_idx] = rec;
    }
}
