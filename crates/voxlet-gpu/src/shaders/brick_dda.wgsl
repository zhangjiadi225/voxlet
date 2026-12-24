// Pass 1B: Instanced OBB 3D-DDA Voxel Raymarching Shader

struct BrickInstanceIn {
    @location(1) w_col0: vec4<f32>,
    @location(2) w_col1: vec4<f32>,
    @location(3) w_col2: vec4<f32>,
    @location(4) w_col3: vec4<f32>,
    @location(5) inv_col0: vec4<f32>,
    @location(6) inv_col1: vec4<f32>,
    @location(7) inv_col2: vec4<f32>,
    @location(8) inv_col3: vec4<f32>,
    @location(9) dims_offset: vec4<u32>,
    @location(10) pivot_outline: vec4<f32>,
    @location(11) deform_params: vec4<f32>,
    @location(12) remap_packed: vec2<u32>,
};

struct BrickVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) inst_id: u32,
    @location(1) @interpolate(flat) w_col0: vec4<f32>,
    @location(2) @interpolate(flat) w_col1: vec4<f32>,
    @location(3) @interpolate(flat) w_col2: vec4<f32>,
    @location(4) @interpolate(flat) w_col3: vec4<f32>,
    @location(5) @interpolate(flat) inv_col0: vec4<f32>,
    @location(6) @interpolate(flat) inv_col1: vec4<f32>,
    @location(7) @interpolate(flat) inv_col2: vec4<f32>,
    @location(8) @interpolate(flat) inv_col3: vec4<f32>,
    @location(9) @interpolate(flat) dims_offset: vec4<u32>,
    @location(10) @interpolate(flat) pivot_outline: vec4<f32>,
    @location(11) @interpolate(flat) deform_params: vec4<f32>,
    @location(12) @interpolate(flat) remap_packed: vec2<u32>,
};

@vertex
fn vs_brick(@location(0) unit_corner: vec3<f32>, @builtin(instance_index) inst_id: u32, inst: BrickInstanceIn) -> BrickVsOut {
    let world_mat = mat4x4<f32>(inst.w_col0, inst.w_col1, inst.w_col2, inst.w_col3);
    let dims = vec3<f32>(f32(inst.dims_offset.x), f32(inst.dims_offset.y), f32(inst.dims_offset.z));
    let pad = inst.deform_params.z;
    let local_min = -inst.pivot_outline.xyz * dims - vec3<f32>(pad);
    let local_max = (vec3<f32>(1.0) - inst.pivot_outline.xyz) * dims + vec3<f32>(pad);
    let local_pos = mix(local_min, local_max, unit_corner);
    let world_pos = (world_mat * vec4<f32>(local_pos, 1.0)).xyz;

    var out: BrickVsOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.inst_id = inst_id;
    out.w_col0 = inst.w_col0;
    out.w_col1 = inst.w_col1;
    out.w_col2 = inst.w_col2;
    out.w_col3 = inst.w_col3;
    out.inv_col0 = inst.inv_col0;
    out.inv_col1 = inst.inv_col1;
    out.inv_col2 = inst.inv_col2;
    out.inv_col3 = inst.inv_col3;
    out.dims_offset = inst.dims_offset;
    out.pivot_outline = inst.pivot_outline;
    out.deform_params = inst.deform_params;
    out.remap_packed = inst.remap_packed;
    return out;
}

fn apply_palette_remap(raw_mat: u32, remap: vec2<u32>) -> u32 {
    if (raw_mat == 0u) {
        return 0u;
    }
    let f0 = remap.x & 255u;
    if (f0 != 0u && raw_mat == f0) { return (remap.x >> 8u) & 255u; }
    let f1 = (remap.x >> 16u) & 255u;
    if (f1 != 0u && raw_mat == f1) { return (remap.x >> 24u) & 255u; }
    let f2 = remap.y & 255u;
    if (f2 != 0u && raw_mat == f2) { return (remap.y >> 8u) & 255u; }
    let f3 = (remap.y >> 16u) & 255u;
    if (f3 != 0u && raw_mat == f3) { return (remap.y >> 24u) & 255u; }
    return raw_mat;
}

fn sample_brick_voxel(ix: i32, iy: i32, iz: i32, dims: vec3<i32>, base_offset: u32, twist_yaw: f32) -> u32 {
    var sx = ix;
    var sy = iy;
    if (abs(twist_yaw) > 0.001 && dims.z > 1) {
        let u = f32(iz) / f32(dims.z - 1);
        let ang = -twist_yaw * u;
        let cx = f32(dims.x) * 0.5;
        let cy = f32(dims.y) * 0.5;
        let dx = (f32(ix) + 0.5) - cx;
        let dy = (f32(iy) + 0.5) - cy;
        let c = cos(ang);
        let s = sin(ang);
        sx = i32(floor(cx + dx * c - dy * s));
        sy = i32(floor(cy + dx * s + dy * c));
    }
    if (sx < 0 || sy < 0 || iz < 0 || sx >= dims.x || sy >= dims.y || iz >= dims.z) {
        return 0u;
    }
    let flat_idx = u32((iz * dims.y + sy) * dims.x + sx);
    return read_pool_byte(base_offset + flat_idx);
}

@fragment
fn fs_brick(in: BrickVsOut) -> RaymarchedGbufferOutput {
    let world_mat = mat4x4<f32>(in.w_col0, in.w_col1, in.w_col2, in.w_col3);
    let inv_mat = mat4x4<f32>(in.inv_col0, in.inv_col1, in.inv_col2, in.inv_col3);
    let dims_i = vec3<i32>(i32(in.dims_offset.x), i32(in.dims_offset.y), i32(in.dims_offset.z));
    let dims_f = vec3<f32>(f32(dims_i.x), f32(dims_i.y), f32(dims_i.z));
    let pad = in.deform_params.z;

    let ndc_x = (in.clip_pos.x / u_cam.viewport_time.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.clip_pos.y / u_cam.viewport_time.y) * 2.0;
    let ro_world = u_cam.cam_origin.xyz
        + u_cam.cam_right.xyz * (ndc_x * u_cam.cam_right.w)
        + u_cam.cam_up.xyz * (ndc_y * u_cam.cam_up.w);
    let rd_world = u_cam.cam_forward.xyz;

    let ro_bone = (inv_mat * vec4<f32>(ro_world, 1.0)).xyz;
    let rd_bone = (inv_mat * vec4<f32>(rd_world, 0.0)).xyz;
    let ro_vox = ro_bone + in.pivot_outline.xyz * dims_f;
    let rd_vox = rd_bone;

    let safe_rd = select(
        select(rd_vox, vec3<f32>(1e-6), abs(rd_vox) < vec3<f32>(1e-6) && rd_vox >= vec3<f32>(0.0)),
        vec3<f32>(-1e-6),
        abs(rd_vox) < vec3<f32>(1e-6) && rd_vox < vec3<f32>(0.0)
    );
    let inv_rd = 1.0 / safe_rd;

    let box_min = vec3<f32>(-pad, -pad, 0.0);
    let box_max = dims_f + vec3<f32>(pad, pad, 0.0);
    let t0s = (box_min - ro_vox) * inv_rd;
    let t1s = (box_max - ro_vox) * inv_rd;
    let tsmaller = min(t0s, t1s);
    let tbigger = max(t0s, t1s);
    let t_enter = max(0.0, max(tsmaller.x, max(tsmaller.y, tsmaller.z)));
    let t_exit = min(tbigger.x, min(tbigger.y, tbigger.z));

    if (t_exit <= t_enter) {
        discard;
    }

    let entry_p = ro_vox + safe_rd * (t_enter + 1e-4);
    var cell = vec3<i32>(floor(entry_p));
    let step_dir = vec3<i32>(sign(safe_rd));
    let t_delta = abs(inv_rd);

    let next_bound = vec3<f32>(
        select(f32(cell.x), f32(cell.x + 1), step_dir.x > 0),
        select(f32(cell.y), f32(cell.y + 1), step_dir.y > 0),
        select(f32(cell.z), f32(cell.z + 1), step_dir.z > 0)
    );
    var t_max = t_enter + (next_bound - entry_p) * inv_rd;

    var local_normal = vec3<f32>(0.0, 0.0, 1.0);
    if (tsmaller.x >= tsmaller.y && tsmaller.x >= tsmaller.z) {
        local_normal = vec3<f32>(-f32(step_dir.x), 0.0, 0.0);
    } else if (tsmaller.y >= tsmaller.x && tsmaller.y >= tsmaller.z) {
        local_normal = vec3<f32>(0.0, -f32(step_dir.y), 0.0);
    } else {
        local_normal = vec3<f32>(0.0, 0.0, -f32(step_dir.z));
    }

    var t_cur = t_enter;
    var hit_mat = 0u;
    let base_off = in.dims_offset.w;
    let twist = in.deform_params.x;
    let max_steps = min(144, dims_i.x + dims_i.y + dims_i.z + i32(pad * 4.0) + 6);

    for (var i = 0; i < max_steps; i = i + 1) {
        if (t_cur > t_exit) {
            break;
        }
        let raw_v = sample_brick_voxel(cell.x, cell.y, cell.z, dims_i, base_off, twist);
        if (raw_v != 0u) {
            hit_mat = apply_palette_remap(raw_v, in.remap_packed);
            break;
        }
        if (t_max.x < t_max.y) {
            if (t_max.x < t_max.z) {
                t_cur = t_max.x;
                t_max.x += t_delta.x;
                cell.x += step_dir.x;
                local_normal = vec3<f32>(-f32(step_dir.x), 0.0, 0.0);
            } else {
                t_cur = t_max.z;
                t_max.z += t_delta.z;
                cell.z += step_dir.z;
                local_normal = vec3<f32>(0.0, 0.0, -f32(step_dir.z));
            }
        } else {
            if (t_max.y < t_max.z) {
                t_cur = t_max.y;
                t_max.y += t_delta.y;
                cell.y += step_dir.y;
                local_normal = vec3<f32>(0.0, -f32(step_dir.y), 0.0);
            } else {
                t_cur = t_max.z;
                t_max.z += t_delta.z;
                cell.z += step_dir.z;
                local_normal = vec3<f32>(0.0, 0.0, -f32(step_dir.z));
            }
        }
    }

    if (hit_mat == 0u) {
        discard;
    }

    let p_vox = ro_vox + safe_rd * t_cur;
    let frac_cell = fract(p_vox) - vec3<f32>(0.5);
    let air_cell = cell + vec3<i32>(local_normal);
    var ao = 1.0;
    if (abs(local_normal.z) > 0.5) {
        let sx = select(-1, 1, frac_cell.x >= 0.0);
        let sy = select(-1, 1, frac_cell.y >= 0.0);
        let n1 = sample_brick_voxel(air_cell.x + sx, air_cell.y, air_cell.z, dims_i, base_off, twist) != 0u;
        let n2 = sample_brick_voxel(air_cell.x, air_cell.y + sy, air_cell.z, dims_i, base_off, twist) != 0u;
        if (n1 || n2) { ao = select(0.76, 0.58, n1 && n2); }
    } else if (abs(local_normal.x) > 0.5) {
        let sy = select(-1, 1, frac_cell.y >= 0.0);
        let sz = select(-1, 1, frac_cell.z >= 0.0);
        let n1 = sample_brick_voxel(air_cell.x, air_cell.y + sy, air_cell.z, dims_i, base_off, twist) != 0u;
        let n2 = sample_brick_voxel(air_cell.x, air_cell.y, air_cell.z + sz, dims_i, base_off, twist) != 0u;
        if (n1 || n2) { ao = select(0.78, 0.60, n1 && n2); }
    } else {
        let sx = select(-1, 1, frac_cell.x >= 0.0);
        let sz = select(-1, 1, frac_cell.z >= 0.0);
        let n1 = sample_brick_voxel(air_cell.x + sx, air_cell.y, air_cell.z, dims_i, base_off, twist) != 0u;
        let n2 = sample_brick_voxel(air_cell.x, air_cell.y, air_cell.z + sz, dims_i, base_off, twist) != 0u;
        if (n1 || n2) { ao = select(0.78, 0.60, n1 && n2); }
    }

    let hit_bone = (p_vox - in.pivot_outline.xyz * dims_f);
    let hit_world = (world_mat * vec4<f32>(hit_bone, 1.0)).xyz;
    let world_normal = normalize((world_mat * vec4<f32>(local_normal, 0.0)).xyz);

    let slot = resolve_material_color(hit_mat);
    let base_col = mix(slot.day_rgba.rgb, slot.night_rgba.rgb, u_cam.viewport_time.w * 0.55);
    let id_rg = encode_outline_id(u32(in.pivot_outline.w));

    var out: RaymarchedGbufferOutput;
    out.depth = compute_ortho_depth(hit_world);
    out.albedo_emissive = vec4<f32>(base_col, slot.params.x);
    out.normal_ao = vec4<f32>(world_normal * 0.5 + 0.5, ao);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, slot.params.w / 16.0, slot.params.y);
    return out;
}
