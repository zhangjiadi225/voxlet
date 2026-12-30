// Pass 1C: Instanced 2.5D Depth-Tested Pixel Cards & GPU Wind Field

struct CardInstanceIn {
    @location(1) anchor_yaw: vec4<f32>,
    @location(2) size_pivot: vec4<f32>,
    @location(3) tex_meta: vec4<u32>,
    @location(4) wind_pitch: vec4<f32>,
    @location(5) blend_meta: vec4<u32>,
    @location(6) uv_x: vec4<f32>,
    @location(7) uv_y: vec4<f32>,
};

struct CardVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec3<f32>,
    @location(3) @interpolate(flat) tex_meta: vec4<u32>,
    @location(4) @interpolate(flat) blend_meta: vec4<u32>,
    @location(5) world_right: vec3<f32>,
    @location(6) world_up: vec3<f32>,
};

fn unpack_snorm16(bits: u32) -> f32 {
    let v = bits & 65535u;
    return select(f32(v), f32(i32(v) - 65536), v >= 32768u) / 32767.0;
}

@vertex
fn vs_card(@location(0) quad_uv: vec2<f32>, inst: CardInstanceIn) -> CardVsOut {
    let facing = inst.tex_meta.w & 63u;
    let size = inst.size_pivot.xy;
    let piv = inst.size_pivot.zw;
    var local_xy = (quad_uv - piv) * size;

    let stepped_t = floor(u_cam.viewport_time.z * 12.0) / 12.0;
    let wind_amp = inst.wind_pitch.y * u_cam.wind_params.z;

    let ffd_bend = unpack_snorm16(inst.blend_meta.z);
    let ffd_squash = unpack_snorm16(inst.blend_meta.z >> 16u);
    let ffd_hair_wave = unpack_snorm16(inst.blend_meta.w);

    // Smooth 2D mesh FFD deformation in local card space before world projection.
    local_xy.y *= (1.0 + ffd_squash * 0.09);
    local_xy.x *= (1.0 - ffd_squash * 0.05);
    let h_norm = clamp(quad_uv.y, 0.0, 1.0);
    local_xy.x += ffd_bend * h_norm * h_norm * size.x * 0.14;
    let edge_w = smoothstep(0.16, 0.48, abs(quad_uv.x - 0.5)) * smoothstep(0.18, 0.88, h_norm);
    local_xy.x += sin(stepped_t * 5.4 + h_norm * 6.2 + inst.wind_pitch.x) * ffd_hair_wave * edge_w * size.x * 0.065;
    local_xy.y += cos(stepped_t * 5.4 + quad_uv.x * 5.0) * ffd_hair_wave * edge_w * size.y * 0.025;

    let yaw = inst.anchor_yaw.w;
    let pitch = inst.wind_pitch.z;
    let roll = inst.wind_pitch.w;

    var right_dir = vec3<f32>(1.0, 0.0, 0.0);
    var up_dir = vec3<f32>(0.0, 0.0, 1.0);
    var normal = vec3<f32>(0.0, -1.0, 0.0);

    if (facing == 0u) {
        // Cylindrical Z-up yaw billboard: faces camera azimuth while staying upright inside its AABB,
        // with in-plane 2D `roll` rotation for articulated anime/pixel limbs & sprites.
        let cam_r = normalize(u_cam.cam_right.xyz);
        let world_up = vec3<f32>(0.0, 0.0, 1.0);
        let cr = cos(roll);
        let sr = sin(roll);
        right_dir = cam_r * cr + world_up * sr;
        up_dir = -cam_r * sr + world_up * cr;
        normal = normalize(cross(right_dir, up_dir));
    } else {
        // Full 3D ZYX orthonormal basis (`yaw`, `pitch`, `roll`) for FixedPlane / HangingBanner cards.
        let cy = cos(yaw);
        let sy = sin(yaw);
        let cp = cos(pitch);
        let sp = sin(pitch);
        let cr = cos(roll);
        let sr = sin(roll);

        let rx = vec3<f32>(cy * cp, sy * cp, -sp);
        let ry = vec3<f32>(cy * sp * sr - sy * cr, sy * sp * sr + cy * cr, cp * sr);
        let rz = vec3<f32>(cy * sp * cr + sy * sr, sy * sp * cr - cy * sr, cp * cr);
        right_dir = normalize(rx);
        normal = normalize(-ry);
        up_dir = normalize(rz);
    }

    var sway_offset = vec3<f32>(0.0);
    if (facing == 2u) {
        let hang = clamp(1.0 - quad_uv.y, 0.0, 1.0);
        let wave = sin(stepped_t * 3.1 + inst.wind_pitch.x + hang * 2.6) * wind_amp * hang;
        sway_offset = vec3<f32>(u_cam.wind_params.x, u_cam.wind_params.y, 0.12) * wave;
    } else if (wind_amp > 0.01) {
        let top_factor = clamp(quad_uv.y, 0.0, 1.0);
        let wave = sin(stepped_t * 2.4 + inst.wind_pitch.x) * wind_amp * top_factor * 0.6;
        sway_offset = vec3<f32>(u_cam.wind_params.x, u_cam.wind_params.y, 0.0) * wave;
    }

    let world_pos = inst.anchor_yaw.xyz + right_dir * local_xy.x + up_dir * local_xy.y + sway_offset;

    var out: CardVsOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.world_normal = normal;
    // Interpolate homogeneous texture coordinates across the whole card.
    // Divide in the fragment stage to avoid seams at triangle boundaries.
    let tex = vec3<f32>(quad_uv.x, 1.0 - quad_uv.y, 1.0);
    out.uv = vec3<f32>(
        dot(inst.uv_x.xyz, tex),
        dot(inst.uv_y.xyz, tex),
        dot(vec3<f32>(inst.uv_x.w, inst.uv_y.w, 1.0), tex)
    );
    out.tex_meta = inst.tex_meta;
    out.blend_meta = inst.blend_meta;
    out.world_right = right_dir;
    out.world_up = up_dir;
    if (facing == 3u || facing == 4u) {
        // A backdrop is a camera layer. Do not inherit actor pivot, wind or FFD.
        out.clip_pos = vec4<f32>(quad_uv * 2.0 - 1.0, 0.999, 1.0);
        out.uv = tex;
        out.world_normal = -u_cam.cam_forward.xyz;
    }
    return out;
}

fn card_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn sample_card_rgba(tex_meta: vec4<u32>, frame_off: u32, pix_idx: u32) -> vec4<f32> {
    if ((tex_meta.w & 128u) != 0u) {
        return grid_rgba(frame_off | tex_meta.y, pix_idx);
    }
    if ((tex_meta.w & 64u) != 0u) {
        let pal_idx = read_pool_byte(frame_off + pix_idx);
        return unpack4x8unorm(s_voxel_pool[tex_meta.y + pal_idx]);
    }
    return vec4<f32>(0.0);
}

fn grid_material(grid: vec4u, frame: u32, id: u32) -> u32 {
    if (grid.y == 0u) { return read_pool_byte(frame + id); }
    let slot = grid_slot(frame, id);
    return read_pool_byte(slot);
}

fn sample_card_bevel_height(
    tex_meta: vec4<u32>,
    src_base: u32,
    blend: f32,
    w: i32,
    h: i32,
    x: i32,
    y: i32,
) -> f32 {
    if (x < 0 || y < 0 || x >= w || y >= h) {
        return 0.0;
    }
    let idx = u32(y * w + x);
    let dst_base = tex_meta.z;
    let d = sample_card_rgba(tex_meta, dst_base, idx);
    var rgba = d;
    if (blend > 0.002 && blend < 0.998 && src_base != dst_base) {
        let s = sample_card_rgba(tex_meta, src_base, idx);
        rgba = mix(s, d, blend);
    }
    if (rgba.a < 0.5) {
        return 0.0;
    }
    return 0.45 + 0.55 * card_luma(rgba.rgb);
}

@fragment
fn fs_card(in: CardVsOut) -> RaymarchedGbufferOutput {
    let w = i32(max(in.tex_meta.x & 65535u, 1u));
    let h = i32(max(in.tex_meta.x >> 16u, 1u));
    let facing = in.tex_meta.w & 63u;
    let background = facing == 3u || facing == 4u;
    var uv = clamp(in.uv.xy / in.uv.z, vec2<f32>(0.0), vec2<f32>(1.0));
    let aspect = u_cam.viewport_time.x / u_cam.viewport_time.y;
    if (facing == 3u) {
        // Cover, cropping around the center rather than stretching the artwork.
        let ratio = aspect * f32(h) / f32(w);
        uv = (uv - 0.5) * min(vec2<f32>(ratio, 1.0 / ratio), vec2<f32>(1.0)) + 0.5;
    } else if (facing == 4u) {
        // 60-degree vertical sky lens also works with orthographic foregrounds.
        let ray = normalize(u_cam.cam_forward.xyz
            + 0.57735027 * ((uv.x * 2.0 - 1.0) * aspect * u_cam.cam_right.xyz
                          + (1.0 - uv.y * 2.0) * u_cam.cam_up.xyz));
        uv = vec2<f32>(fract(0.5 + atan2(ray.x, ray.y) / 6.2831853),
            0.5 - asin(clamp(ray.z, -1.0, 1.0)) / 3.14159265);
    }
    let tx = clamp(i32(floor(uv.x * f32(w))), 0, w - 1);
    let is_true_color = (in.tex_meta.w & 192u) != 0u;
    let ffd_blink = f32(in.blend_meta.w >> 16u) / 65535.0;
    var uv_y = uv.y;
    if (!background && is_true_color && ffd_blink > 0.15 && uv_y >= 0.24 && uv_y <= 0.38) {
        let eye_scale = max(1.0 - ffd_blink * 0.55, 0.25);
        uv_y = clamp(0.31 + (uv_y - 0.31) / eye_scale, 0.24, 0.38);
    }
    let ty = clamp(i32(floor(uv_y * f32(h))), 0, h - 1);
    let outline_grp = in.tex_meta.w >> 8u;
    let id_rg = encode_outline_id(outline_grp);

    var out: RaymarchedGbufferOutput;
    out.depth = select(compute_ortho_depth(in.world_pos), 0.999, background);
    let pix_idx = u32(ty * w + tx);
    let b = f32(in.blend_meta.y) / 65535.0;
    let blending = b > 0.002 && b < 0.998 && in.blend_meta.x != in.tex_meta.z;
    if (is_true_color) {
        let dst_rgba = sample_card_rgba(in.tex_meta, in.tex_meta.z, pix_idx);
        var out_rgb = dst_rgba.rgb;
        if (blending) {
            let src_rgba = sample_card_rgba(in.tex_meta, in.blend_meta.x, pix_idx);
            let a_mix = mix(src_rgba.a, dst_rgba.a, b);
            if (a_mix < 0.5) {
                discard;
            }
            let premul = mix(src_rgba.rgb * src_rgba.a, dst_rgba.rgb * dst_rgba.a, b);
            out_rgb = premul / max(a_mix, 0.001);
        } else if (dst_rgba.a < 0.5) {
            discard;
        }
        var out_normal = normalize(in.world_normal);
        let sprite_lit = u_cam.hd2d_params.w;
        if (!background && sprite_lit > 0.01) {
            let h_l = sample_card_bevel_height(in.tex_meta, in.blend_meta.x, b, w, h, tx - 1, ty);
            let h_r = sample_card_bevel_height(in.tex_meta, in.blend_meta.x, b, w, h, tx + 1, ty);
            let h_u = sample_card_bevel_height(in.tex_meta, in.blend_meta.x, b, w, h, tx, ty - 1);
            let h_d = sample_card_bevel_height(in.tex_meta, in.blend_meta.x, b, w, h, tx, ty + 1);
            let dx = h_r - h_l;
            let dy = h_d - h_u;
            let tilt_strength = sprite_lit * 0.85;
            out_normal = normalize(
                out_normal
                    - normalize(in.world_right) * (dx * tilt_strength)
                    + normalize(in.world_up) * (dy * tilt_strength)
            );
        }
        out.albedo_emissive = vec4<f32>(out_rgb, 0.0);
        out.normal_ao = vec4<f32>(out_normal * 0.5 + 0.5, 1.0);
        out.id_mat = vec4<f32>(id_rg.x, id_rg.y, select(7.0, 12.0, background) / 16.0, 0.78);
        return out;
    }

    // Shared-palette cards use index zero for air. Apply the same half-coverage
    // cutout as RGBA cards, blending only when both samples contain material.
    let dst_idx = grid_material(in.tex_meta, in.tex_meta.z, pix_idx);
    var src_idx = dst_idx;
    if (blending) {
        src_idx = grid_material(in.tex_meta, in.blend_meta.x, pix_idx);
    }
    let mat_idx = select(src_idx, dst_idx, b >= 0.5);
    if (mat_idx == 0u) {
        discard;
    }
    var slot = resolve_material_color(mat_idx);
    if (src_idx != dst_idx && src_idx != 0u && dst_idx != 0u) {
        let other = resolve_material_color(select(dst_idx, src_idx, b >= 0.5));
        let weight = min(b, 1.0 - b);
        slot.day_rgba = mix(slot.day_rgba, other.day_rgba, weight);
        slot.night_rgba = mix(slot.night_rgba, other.night_rgba, weight);
        // Material kind is discrete. Keep it from the dominant frame.
        slot.params = vec4<f32>(mix(slot.params.xy, other.params.xy, weight), slot.params.zw);
    }
    let base_col = mix(slot.day_rgba.rgb, slot.night_rgba.rgb, u_cam.viewport_time.w * 0.55);

    out.albedo_emissive = vec4<f32>(base_col, slot.params.x);
    out.normal_ao = vec4<f32>(normalize(in.world_normal) * 0.5 + 0.5, 0.92);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, select(slot.params.w, 12.0, background) / 16.0, slot.params.y);
    return out;
}

// ============================================================================
// Pass 1D: Real-Time 3D GPU Pixel Shatter & Magnet Reassembly
// Explodes every opaque pixel of a card into an orbiting 3D micro-voxel cloud
// with radial wave delay, helical swirl, gravity, floor bounce & sparkle.
// ============================================================================

struct ShatterVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) color_emissive: vec4<f32>,
    @location(3) @interpolate(flat) mat_meta: vec4<f32>, // xy = outline_id, z = mat_kind, w = roughness
};

fn shatter_hash(n: u32) -> f32 {
    var x = n ^ 0x9e3779b9u;
    x = x * 0x85ebca6bu;
    x = x ^ (x >> 13u);
    x = x * 0xc2b2ae35u;
    x = x ^ (x >> 16u);
    return f32(x & 0x00ffffffu) / f32(0x01000000u);
}

struct CardEffectUniform {
    anchor_yaw: vec4<f32>,
    size_pivot: vec4<f32>,
    tex_meta: vec4<u32>,
    wind_pitch: vec4<f32>,
    morph_params: vec4<f32>,
};

@group(1) @binding(4) var<uniform> u_card: CardEffectUniform;

@vertex
fn vs_card_shatter(@builtin(vertex_index) vid: u32, @location(0) pid: u32) -> ShatterVsOut {
    let inst = u_card;
    var empty: ShatterVsOut;
    empty.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    empty.world_pos = vec3<f32>(0.0);
    empty.world_normal = vec3<f32>(0.0, 0.0, 1.0);
    empty.color_emissive = vec4<f32>(0.0);
    empty.mat_meta = vec4<f32>(0.0);

    let w = max(inst.tex_meta.x & 65535u, 1u);
    let h = max(inst.tex_meta.x >> 16u, 1u);
    let px = pid % w;
    let py = pid / w;
    if (py >= h) {
        return empty;
    }

    let is_true_color = (inst.tex_meta.w & 192u) != 0u;
    var rgb = vec3<f32>(0.0);
    var mat_kind = 7.0 / 16.0;
    var roughness = 0.78;
    var base_emissive = 0.0;

    if (is_true_color) {
        let rgba = sample_card_rgba(inst.tex_meta, inst.tex_meta.z, pid);
        if (rgba.a < 0.5) {
            return empty;
        }
        rgb = rgba.rgb;
    } else {
        let mat_idx = grid_material(inst.tex_meta, inst.tex_meta.z, pid);
        if (mat_idx == 0u) {
            return empty;
        }
        let slot = resolve_material_color(mat_idx);
        rgb = mix(slot.day_rgba.rgb, slot.night_rgba.rgb, u_cam.viewport_time.w * 0.55);
        base_emissive = slot.params.x;
        roughness = slot.params.y;
        mat_kind = slot.params.w / 16.0;
    }

    let facing = inst.tex_meta.w & 63u;
    let size = inst.size_pivot.xy;
    let piv = inst.size_pivot.zw;
    let uv_x = (f32(px) + 0.5) / f32(w);
    let uv_y = 1.0 - (f32(py) + 0.5) / f32(h);
    let local_xy = (vec2<f32>(uv_x, uv_y) - piv) * size;

    let yaw = inst.anchor_yaw.w;
    let pitch = inst.wind_pitch.z;
    let roll = inst.wind_pitch.w;
    let cam_r = normalize(u_cam.cam_right.xyz);
    let cam_u = normalize(u_cam.cam_up.xyz);

    var right_dir = cam_r;
    var up_dir = cam_u;
    var normal = normalize(-u_cam.cam_forward.xyz);

    if (facing == 0u) {
        let cr = cos(roll);
        let sr = sin(roll);
        right_dir = cam_r * cr + cam_u * sr;
        up_dir = -cam_r * sr + cam_u * cr;
    } else {
        let cy = cos(yaw);
        let sy = sin(yaw);
        let cp = cos(pitch);
        let sp = sin(pitch);
        let cr = cos(roll);
        let sr = sin(roll);
        right_dir = normalize(vec3<f32>(cy * cp, sy * cp, -sp));
        normal = normalize(-vec3<f32>(cy * sp * sr - sy * cr, sy * sp * sr + cy * cr, cp * sr));
        up_dir = normalize(vec3<f32>(cy * sp * cr + sy * sr, sy * sp * cr - cy * sr, cp * cr));
    }

    let base_pos = inst.anchor_yaw.xyz + right_dir * local_xy.x + up_dir * local_xy.y;

    // Deterministic per-pixel 3D explosion vector + radial wave peel delay
    let seed = (px * 73856093u) ^ (py * 19349663u) ^ (inst.tex_meta.w * 83492791u);
    let r1 = shatter_hash(seed + 1u);
    let r2 = shatter_hash(seed + 2u);
    let r3 = shatter_hash(seed + 3u);

    let from_center = vec2<f32>(uv_x - 0.5, uv_y - 0.5);
    let radial_len = length(from_center);
    let radial_dir = select(vec2<f32>(r1 - 0.5, r2 - 0.5), from_center / max(radial_len, 0.001), radial_len > 0.01);

    let t = clamp(u_cam.effect_params.x, 0.0, 1.0);
    let phase = u_cam.effect_params.y;
    let is_implode = u_cam.effect_params.w > 0.5;

    // Triangle strip with the same diagonal as the original two triangles.
    let corner_uv = vec2<f32>(f32((vid + 1u) & 1u), f32(vid >> 1u));

    var world_center = base_pos;
    var pixel_sz = max(size.x / f32(w), size.y / f32(h));
    var out_rgb = rgb;
    var out_emissive = base_emissive;

    if (is_implode) {
        // Vortex singularity: outer pixels peel in first and spiral into one glowing center point.
        let card_center = inst.anchor_yaw.xyz
            + right_dir * (size.x * (0.5 - piv.x))
            + up_dir * (size.y * (0.5 - piv.y));
        let local_offset = vec2<f32>(
            local_xy.x - size.x * (0.5 - piv.x),
            local_xy.y - size.y * (0.5 - piv.y)
        );
        let outer_delay = clamp(1.0 - radial_len * 1.45, 0.0, 1.0) * 0.28 + r3 * 0.08;
        let local_t = clamp(t * 1.18 - outer_delay * 0.28, 0.0, 1.0);
        let r_scale = pow(max(1.0 - local_t, 0.0), 1.45);
        let twist = local_t * (4.2 + r1 * 2.4) + phase * 1.4 * local_t * (1.0 - local_t);
        let ct = cos(twist);
        let st = sin(twist);
        let rx = (local_offset.x * ct - local_offset.y * st) * r_scale;
        let ry = (local_offset.x * st + local_offset.y * ct) * r_scale;
        let funnel_z = sin(local_t * 3.14159) * (r2 - 0.5) * 10.0 * (1.0 - local_t);
        world_center = card_center + right_dir * rx + up_dir * ry + normal * funnel_z;

        let t_glow = pow(local_t, 2.0);
        pixel_sz = pixel_sz * (1.0 + 0.65 * sin(local_t * 3.14159) + 3.6 * pow(local_t, 3.0));
        out_rgb = mix(rgb, vec3<f32>(0.22, 0.44, 1.0), t_glow * 0.90);
        out_emissive = clamp(base_emissive + pow(local_t, 1.4) * 0.95, 0.0, 1.0);
    } else {
        let delay = clamp(1.0 - radial_len * 1.5, 0.0, 1.0) * 0.35 + r3 * 0.15;
        let local_t = clamp((t * 1.25 - delay * 0.25), 0.0, 1.0);

        // Tight, cinematic 3D burst radius so the whole colorful voxel cloud stays inside the viewport
        let spread_xy = (5.0 + r1 * 10.5) * (0.45 + radial_len * 1.15);
        let depth_scatter = (r2 - 0.5) * 18.0; // ±9 voxels real 3D cloud thickness for 3D orbiting
        let swirl_ang = (r3 * 6.28318) + phase * (1.8 + r1 * 1.4) * local_t;

        var disp = right_dir * (radial_dir.x * spread_xy + cos(swirl_ang) * 2.2 * local_t)
            + up_dir * (radial_dir.y * spread_xy * 0.8 + (r3 - 0.25) * 7.5)
            + normal * (depth_scatter + sin(swirl_ang) * 2.8 * local_t);

        // Upward pop impulse + gentle parabolic gravity arc
        let pop_z = 9.0 * local_t * (1.0 - local_t * 0.85) - 5.5 * local_t * local_t;
        world_center = base_pos + disp * local_t + vec3<f32>(0.0, 0.0, pop_z);

        // Floor bounce at stage ground plane
        let floor_z = u_cam.effect_params.z + 0.35;
        if (world_center.z < floor_z) {
            world_center.z = floor_z + abs(floor_z - world_center.z) * 0.45;
        }

        pixel_sz = pixel_sz * (1.0 + 0.95 * sin(local_t * 3.14159));
        out_emissive = clamp(base_emissive + 0.24 * sin(local_t * 3.14159), 0.0, 1.0);
    }

    let corner_off = (corner_uv - vec2<f32>(0.5, 0.5)) * pixel_sz;
    let world_pos = world_center + cam_r * corner_off.x + cam_u * corner_off.y;

    let outline_grp = inst.tex_meta.w >> 8u;
    let id_rg = encode_outline_id(outline_grp);

    var out: ShatterVsOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.world_normal = normal;
    out.color_emissive = vec4<f32>(out_rgb, out_emissive);
    out.mat_meta = vec4<f32>(id_rg.x, id_rg.y, mat_kind, roughness);
    return out;
}

@fragment
fn fs_card_shatter(in: ShatterVsOut) -> RaymarchedGbufferOutput {
    var out: RaymarchedGbufferOutput;
    out.depth = compute_ortho_depth(in.world_pos);
    out.albedo_emissive = in.color_emissive;
    out.normal_ao = vec4<f32>(normalize(in.world_normal) * 0.5 + 0.5, 1.0);
    out.id_mat = in.mat_meta;
    return out;
}

// ============================================================================
// Pass 1E: 1-to-1 Color-Matched GPU Pixel Flow Morph (Cross-Clip & Sub-Frame)
// ============================================================================

@vertex
fn vs_card_morph(
    @builtin(vertex_index) vid: u32,
    @location(0) src_xy: vec2<f32>,
    @location(1) dst_xy: vec2<f32>,
    @location(2) rgba_pair: vec2<u32>,
    @location(3) meta_pad: vec2<u32>,
) -> ShatterVsOut {
    var empty: ShatterVsOut;
    empty.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    empty.world_pos = vec3<f32>(0.0);
    empty.world_normal = vec3<f32>(0.0, 0.0, 1.0);
    empty.color_emissive = vec4<f32>(0.0);
    empty.mat_meta = vec4<f32>(0.0);

    let t_raw = u_card.morph_params.x;
    let t_clamped = clamp(t_raw, 0.0, 1.0);
    let kind = meta_pad.x & 3u;

    var scale = 1.0;
    if (kind == 1u) {
        scale = 1.0 - t_clamped;
    } else if (kind == 2u) {
        scale = t_clamped;
    }
    if (scale < 0.05) {
        return empty;
    }

    let size = u_card.size_pivot.xy;
    let piv = u_card.size_pivot.zw;
    let yaw = u_card.anchor_yaw.w;
    let pitch = u_card.wind_pitch.z;
    let roll = u_card.wind_pitch.w;
    let facing = u32(round(u_card.morph_params.w)) & 63u;

    let cam_r = normalize(u_cam.cam_right.xyz);
    let cam_u = normalize(u_cam.cam_up.xyz);
    var right_dir = cam_r;
    var up_dir = cam_u;
    var normal = normalize(-u_cam.cam_forward.xyz);

    if (facing == 0u) {
        let cr = cos(roll);
        let sr = sin(roll);
        right_dir = cam_r * cr + cam_u * sr;
        up_dir = -cam_r * sr + cam_u * cr;
    } else {
        let cy = cos(yaw);
        let sy = sin(yaw);
        let cp = cos(pitch);
        let sp = sin(pitch);
        let cr = cos(roll);
        let sr = sin(roll);
        right_dir = normalize(vec3<f32>(cy * cp, sy * cp, -sp));
        normal = normalize(-vec3<f32>(cy * sp * sr - sy * cr, sy * sp * sr + cy * cr, cp * sr));
        up_dir = normalize(vec3<f32>(cy * sp * cr + sy * sr, sy * sp * cr - cy * sr, cp * cr));
    }

    let seed_f = f32((meta_pad.x >> 8u) & 255u) / 255.0;
    let delta_uv = dst_xy - src_xy;
    let move_len = length(delta_uv);
    let motion_gate = clamp(move_len * 40.0, 0.0, 1.0);
    let arc_env = sin(t_clamped * 3.14159) * u_card.morph_params.y;
    let arc_depth = arc_env * motion_gate * (move_len * 18.0 + seed_f * 2.5) + motion_gate * 0.35 + seed_f * 0.04;
    let arc_swirl = vec2<f32>(-delta_uv.y, delta_uv.x) * (arc_env * 0.28 * (seed_f - 0.5));

    let cur_uv = mix(src_xy, dst_xy, t_raw) + arc_swirl;
    let local_xy = (cur_uv - piv) * size;
    let world_center = u_card.anchor_yaw.xyz
        + right_dir * local_xy.x
        + up_dir * local_xy.y
        + normal * arc_depth;

    var corner_uv = vec2<f32>(0.0, 0.0);
    if (vid == 1u) {
        corner_uv = vec2<f32>(1.0, 0.0);
    } else if (vid == 2u || vid == 4u) {
        corner_uv = vec2<f32>(1.0, 1.0);
    } else if (vid == 5u) {
        corner_uv = vec2<f32>(0.0, 1.0);
    }
    let overlap = mix(1.06, 1.24, motion_gate);
    let px_boost = 1.0 + arc_env * min(move_len * 2.2, 0.55);
    let pixel_sz = u_card.morph_params.z * overlap * scale * px_boost;
    let corner_off = (corner_uv - vec2<f32>(0.5, 0.5)) * pixel_sz;
    let world_pos = world_center + cam_r * corner_off.x + cam_u * corner_off.y;

    let src_rgb = unpack4x8unorm(rgba_pair.x).rgb;
    let dst_rgb = unpack4x8unorm(rgba_pair.y).rgb;
    let out_rgb = mix(src_rgb, dst_rgb, t_clamped);
    let sparkle = arc_env * min(move_len * 0.9, 0.18);

    let outline_grp = u_card.tex_meta.w >> 8u;
    let id_rg = encode_outline_id(outline_grp);

    var out: ShatterVsOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.world_normal = normal;
    out.color_emissive = vec4<f32>(out_rgb, clamp(sparkle, 0.0, 1.0));
    out.mat_meta = vec4<f32>(id_rg.x, id_rg.y, 7.0 / 16.0, 0.78);
    return out;
}

// ============================================================================
// Pass 1F: Universal 3D World-Space Particle Morph (Cross-Form & Multi-Card)
// ============================================================================

@vertex
fn vs_particle_morph(
    @builtin(vertex_index) vid: u32,
    @location(0) src_pos_size: vec4<f32>,
    @location(1) dst_pos_size: vec4<f32>,
    @location(2) rgba_pair: vec2<u32>,
    @location(3) meta_pad: vec2<u32>,
) -> ShatterVsOut {
    var empty: ShatterVsOut;
    empty.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    empty.world_pos = vec3<f32>(0.0);
    empty.world_normal = vec3<f32>(0.0, 0.0, 1.0);
    empty.color_emissive = vec4<f32>(0.0);
    empty.mat_meta = vec4<f32>(0.0);

    let use_per_particle_blend = u_cam.morph_params.w > 0.5;
    let t_raw = select(u_cam.morph_params.x, f32(meta_pad.y >> 16u) / 65535.0, use_per_particle_blend);
    let t_clamped = clamp(t_raw, 0.0, 1.0);
    let kind = meta_pad.x & 3u;

    var scale = 1.0;
    if (kind == 1u) {
        scale = 1.0 - t_clamped;
    } else if (kind == 2u) {
        scale = t_clamped;
    }
    if (scale < 0.04) {
        return empty;
    }

    let seed_f = f32((meta_pad.x >> 8u) & 255u) / 255.0;
    let arc_strength = u_cam.morph_params.y;
    let style = u32(round(u_cam.morph_params.z));
    let arc_env = sin(t_clamped * 3.14159265) * arc_strength;

    let src_pos = src_pos_size.xyz;
    let dst_pos = dst_pos_size.xyz;
    let delta = dst_pos - src_pos;
    let move_len = length(delta);
    let motion_gate = clamp(move_len * 2.5, 0.0, 1.0);

    let cam_r = normalize(u_cam.cam_right.xyz);
    let cam_u = normalize(u_cam.cam_up.xyz);
    let cam_f = normalize(u_cam.cam_forward.xyz);
    let normal = -cam_f;

    var world_center = mix(src_pos, dst_pos, t_raw);
    var sparkle = arc_env * min(move_len * 0.08, 0.22);

    if (style == 1u) {
        // Style 1: Helical vortex around midpoint along camera forward axis
        let mid = (src_pos + dst_pos) * 0.5;
        let rel = world_center - mid;
        let ang = arc_env * (2.6 + seed_f * 2.4) * select(-1.0, 1.0, (meta_pad.x & 256u) != 0u);
        let ca = cos(ang);
        let sa = sin(ang);
        let r_comp = dot(rel, cam_r);
        let u_comp = dot(rel, cam_u);
        let f_comp = dot(rel, cam_f);
        let rx = r_comp * ca - u_comp * sa;
        let ry = r_comp * sa + u_comp * ca;
        let bloom = 1.0 + arc_env * (0.28 + 0.18 * seed_f);
        world_center = mid + (cam_r * rx + cam_u * ry) * bloom + cam_f * (f_comp + arc_env * (seed_f - 0.5) * 4.5);
        sparkle = clamp(arc_env * 0.35 + 0.10 * sin(t_clamped * 3.14159265), 0.0, 1.0);
    } else if (style == 2u) {
        // Style 2: 3D shatter-reform outward burst then magnetic snap
        let h1 = shatter_hash((meta_pad.x & 0xffffu) * 73856093u + 1u) * 2.0 - 1.0;
        let h2 = shatter_hash((meta_pad.x & 0xffffu) * 19349663u + 2u) * 2.0 - 1.0;
        let h3 = shatter_hash((meta_pad.x & 0xffffu) * 83492791u + 3u) * 2.0 - 1.0;
        var burst_dir = vec3<f32>(h1, h2, h3);
        let blen = length(burst_dir);
        burst_dir = select(cam_u, burst_dir / max(blen, 0.001), blen > 0.01);
        let burst_mag = arc_env * (6.0 + seed_f * 14.0 + min(move_len * 0.35, 10.0));
        world_center = world_center + burst_dir * burst_mag;
        sparkle = clamp(arc_env * 0.45, 0.0, 1.0);
    } else {
        // Style 0: Smooth flow arc + gentle perpendicular swirl
        let move_r = dot(delta, cam_r);
        let move_u = dot(delta, cam_u);
        let swirl = (cam_r * (-move_u) + cam_u * move_r) * (arc_env * 0.22 * (seed_f - 0.5));
        let depth_arc = normal * (arc_env * motion_gate * (min(move_len * 0.18, 6.0) + seed_f * 1.4));
        world_center = world_center + swirl + depth_arc;
    }

    var corner_uv = vec2<f32>(0.0, 0.0);
    if (vid == 1u) {
        corner_uv = vec2<f32>(1.0, 0.0);
    } else if (vid == 2u || vid == 4u) {
        corner_uv = vec2<f32>(1.0, 1.0);
    } else if (vid == 5u) {
        corner_uv = vec2<f32>(0.0, 1.0);
    }

    let base_sz = mix(src_pos_size.w, dst_pos_size.w, t_clamped);
    let pixel_sz = base_sz * scale * (1.0 + 0.35 * arc_env);
    let corner_off = (corner_uv - vec2<f32>(0.5, 0.5)) * pixel_sz;
    let world_pos = world_center + cam_r * corner_off.x + cam_u * corner_off.y;

    let src_rgb = unpack4x8unorm(rgba_pair.x).rgb;
    let dst_rgb = unpack4x8unorm(rgba_pair.y).rgb;
    let out_rgb = mix(src_rgb, dst_rgb, t_clamped);

    let outline_grp = meta_pad.y & 65535u;
    let id_rg = encode_outline_id(outline_grp);

    var out: ShatterVsOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.world_normal = normal;
    out.color_emissive = vec4<f32>(out_rgb, clamp(sparkle, 0.0, 1.0));
    out.mat_meta = vec4<f32>(id_rg.x, id_rg.y, 7.0 / 16.0, 0.78);
    return out;
}
