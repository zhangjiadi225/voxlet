// Pass 1C: Instanced 2.5D Depth-Tested Pixel Cards & GPU Wind Field

struct CardInstanceIn {
    @location(1) anchor_yaw: vec4<f32>,
    @location(2) size_pivot: vec4<f32>,
    @location(3) tex_meta: vec4<u32>,
    @location(4) wind_pitch: vec4<f32>,
};

struct CardVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) tex_meta: vec4<u32>,
};

@vertex
fn vs_card(@location(0) quad_uv: vec2<f32>, inst: CardInstanceIn) -> CardVsOut {
    let facing = inst.tex_meta.w & 127u;
    let size = inst.size_pivot.xy;
    let piv = inst.size_pivot.zw;
    let local_xy = (quad_uv - piv) * size;

    let stepped_t = floor(u_cam.viewport_time.z * 12.0) / 12.0;
    let wind_amp = inst.wind_pitch.y * u_cam.wind_params.z;

    let yaw = inst.anchor_yaw.w;
    let pitch = inst.wind_pitch.z;
    let roll = inst.wind_pitch.w;

    var right_dir = vec3<f32>(1.0, 0.0, 0.0);
    var up_dir = vec3<f32>(0.0, 0.0, 1.0);
    var normal = vec3<f32>(0.0, -1.0, 0.0);

    if (facing == 0u) {
        // Camera-facing billboard with in-plane 2D `roll` rotation for articulated anime/pixel limbs & sprites.
        let cam_r = normalize(u_cam.cam_right.xyz);
        let cam_u = normalize(u_cam.cam_up.xyz);
        let cr = cos(roll);
        let sr = sin(roll);
        right_dir = cam_r * cr + cam_u * sr;
        up_dir = -cam_r * sr + cam_u * cr;
        normal = normalize(-u_cam.cam_forward.xyz);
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
    out.uv = vec2<f32>(quad_uv.x, 1.0 - quad_uv.y);
    out.tex_meta = inst.tex_meta;
    return out;
}

@fragment
fn fs_card(in: CardVsOut) -> RaymarchedGbufferOutput {
    let w = i32(in.tex_meta.x);
    let h = i32(in.tex_meta.y);
    let tx = clamp(i32(floor(in.uv.x * f32(w))), 0, w - 1);
    let ty = clamp(i32(floor(in.uv.y * f32(h))), 0, h - 1);
    let is_rgba = (in.tex_meta.w & 128u) != 0u;
    let outline_grp = in.tex_meta.w >> 8u;
    let id_rg = encode_outline_id(outline_grp);

    var out: RaymarchedGbufferOutput;
    out.depth = compute_ortho_depth(in.world_pos);
    if (is_rgba) {
        let rgba_word = s_voxel_pool[in.tex_meta.z + u32(ty * w + tx)];
        let rgba = unpack4x8unorm(rgba_word);
        if (rgba.a < 0.5) {
            discard;
        }
        out.albedo_emissive = vec4<f32>(rgba.rgb, 0.0);
        out.normal_ao = vec4<f32>(normalize(in.world_normal) * 0.5 + 0.5, 1.0);
        out.id_mat = vec4<f32>(id_rg.x, id_rg.y, 7.0 / 16.0, 0.78);
        return out;
    }

    let mat_idx = read_pool_byte(in.tex_meta.z + u32(ty * w + tx));
    if (mat_idx == 0u) {
        discard;
    }

    let slot = resolve_material_color(mat_idx);
    let base_col = mix(slot.day_rgba.rgb, slot.night_rgba.rgb, u_cam.viewport_time.w * 0.55);

    out.albedo_emissive = vec4<f32>(base_col, slot.params.x);
    out.normal_ao = vec4<f32>(normalize(in.world_normal) * 0.5 + 0.5, 0.92);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, slot.params.w / 16.0, slot.params.y);
    return out;
}
