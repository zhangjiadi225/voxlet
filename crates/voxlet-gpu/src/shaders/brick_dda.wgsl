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

fn oct_decode(ox_u8: u32, oy_u8: u32) -> vec3<f32> {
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

// WGSL discard can leave a helper invocation running. Return from fs_brick
// on every miss so it cannot fall through to the depth/material writes.
// Keep discard in its own function for native backends where it terminates
// the block. This also keeps repeated WebGPU draws of overlapping bricks stable.
fn discard_brick_fragment() {
    discard;
}

@fragment
fn fs_brick(in: BrickVsOut) -> RaymarchedGbufferOutput {
    let world_mat = mat4x4<f32>(in.w_col0, in.w_col1, in.w_col2, in.w_col3);
    let inv_mat = mat4x4<f32>(in.inv_col0, in.inv_col1, in.inv_col2, in.inv_col3);
    let dims_i = vec3<i32>(i32(in.dims_offset.x), i32(in.dims_offset.y), i32(in.dims_offset.z));
    let dims_f = vec3<f32>(f32(dims_i.x), f32(dims_i.y), f32(dims_i.z));
    let is_sparse = in.deform_params.w > 0.5;
    let pad = select(in.deform_params.z, 0.0, is_sparse);

    let ndc_x = (in.clip_pos.x / u_cam.viewport_time.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.clip_pos.y / u_cam.viewport_time.y) * 2.0;
    let cam_ray = compute_camera_ray(ndc_x, ndc_y);
    let ro_world = cam_ray.ro;
    let rd_world = cam_ray.rd;

    let ro_bone = (inv_mat * vec4<f32>(ro_world, 1.0)).xyz;
    let rd_bone = (inv_mat * vec4<f32>(rd_world, 0.0)).xyz;
    let ro_vox = ro_bone + in.pivot_outline.xyz * dims_f;
    let rd_vox = rd_bone;

    let safe_rd = select(
        select(rd_vox, vec3<f32>(1e-6), (abs(rd_vox) < vec3<f32>(1e-6)) & (rd_vox >= vec3<f32>(0.0))),
        vec3<f32>(-1e-6),
        (abs(rd_vox) < vec3<f32>(1e-6)) & (rd_vox < vec3<f32>(0.0))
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
        discard_brick_fragment();
        return RaymarchedGbufferOutput();
    }

    let step_dir = vec3<i32>(sign(safe_rd));
    let t_delta = abs(inv_rd);
    var local_normal = vec3<f32>(0.0, 0.0, 1.0);
    if (tsmaller.x >= tsmaller.y && tsmaller.x >= tsmaller.z) {
        local_normal = vec3<f32>(-f32(step_dir.x), 0.0, 0.0);
    } else if (tsmaller.y >= tsmaller.x && tsmaller.y >= tsmaller.z) {
        local_normal = vec3<f32>(0.0, -f32(step_dir.y), 0.0);
    } else {
        local_normal = vec3<f32>(0.0, 0.0, -f32(step_dir.z));
    }

    if (is_sparse) {
        let gx = i32(in.remap_packed.x & 65535u);
        let gy = i32((in.remap_packed.x >> 16u) & 65535u);
        let gz = i32(in.remap_packed.y & 65535u);
        let macro_base = in.dims_offset.w;
        let blocks_base = macro_base + u32(gx * gy * gz);
        let entry_p = clamp(ro_vox + safe_rd * (t_enter + 1e-4), vec3<f32>(0.0), dims_f - vec3<f32>(1e-4));
        var cell = vec3<i32>(floor(entry_p));
        let next_bound0 = vec3<f32>(
            select(f32(cell.x), f32(cell.x + 1), step_dir.x > 0),
            select(f32(cell.y), f32(cell.y + 1), step_dir.y > 0),
            select(f32(cell.z), f32(cell.z + 1), step_dir.z > 0)
        );
        var t_max = t_enter + (next_bound0 - entry_p) * inv_rd;
        var t_cur = t_enter;
        var hit = false;
        var hit_rgba = vec3<f32>(0.0);
        var hit_norm = local_normal;
        var hit_rough = 0.72;
        var hit_emissive = 0.0;
        var hit_metallic = 0.0;
        let max_steps = min(2560, (dims_i.x + dims_i.y + dims_i.z) * 2 + 32);

        for (var i = 0; i < max_steps; i = i + 1) {
            if (t_cur > t_exit || cell.x < 0 || cell.y < 0 || cell.z < 0 || cell.x >= dims_i.x || cell.y >= dims_i.y || cell.z >= dims_i.z) {
                break;
            }
            let mx = cell.x >> 3u;
            let my = cell.y >> 3u;
            let mz = cell.z >> 3u;
            if (mx >= gx || my >= gy || mz >= gz) {
                break;
            }
            let entry = s_voxel_pool[macro_base + u32((mz * gy + my) * gx + mx)];
            if (entry == 0xffffffffu) {
                // Skip the entire empty 8×8×8 macro block in one step!
                let mb_x = f32(select(mx * 8, (mx + 1) * 8, step_dir.x > 0));
                let mb_y = f32(select(my * 8, (my + 1) * 8, step_dir.y > 0));
                let mb_z = f32(select(mz * 8, (mz + 1) * 8, step_dir.z > 0));
                let tx = (mb_x - ro_vox.x) * inv_rd.x;
                let ty = (mb_y - ro_vox.y) * inv_rd.y;
                let tz = (mb_z - ro_vox.z) * inv_rd.z;
                var t_skip = tx;
                local_normal = vec3<f32>(-f32(step_dir.x), 0.0, 0.0);
                if (ty < t_skip) {
                    t_skip = ty;
                    local_normal = vec3<f32>(0.0, -f32(step_dir.y), 0.0);
                }
                if (tz < t_skip) {
                    t_skip = tz;
                    local_normal = vec3<f32>(0.0, 0.0, -f32(step_dir.z));
                }
                t_cur = max(t_cur + 1e-3, t_skip + 1e-3);
                let np = ro_vox + safe_rd * t_cur;
                cell = vec3<i32>(floor(np));
                let nb = vec3<f32>(
                    select(f32(cell.x), f32(cell.x + 1), step_dir.x > 0),
                    select(f32(cell.y), f32(cell.y + 1), step_dir.y > 0),
                    select(f32(cell.z), f32(cell.z + 1), step_dir.z > 0)
                );
                t_max = t_cur + (nb - np) * inv_rd;
                continue;
            }
            let lx = cell.x & 7;
            let ly = cell.y & 7;
            let lz = cell.z & 7;
            let bit_idx = u32((lz * 8 + ly) * 8 + lx);
            var w_idx = 0u;
            var rgba_w = 0u;
            if ((entry & 0x80000000u) != 0u) {
                w_idx = blocks_base + (entry & 0x7fffffffu) + bit_idx * 2u;
                rgba_w = s_voxel_pool[w_idx];
            } else {
                let base = blocks_base + entry;
                let word = bit_idx >> 5u;
                let bit = bit_idx & 31u;
                let mask_w = s_voxel_pool[base + word];
                if ((mask_w & (1u << bit)) != 0u) {
                    let packed = s_voxel_pool[base + 16u + (word >> 1u)];
                    let prefix_before = (packed >> ((word & 1u) * 16u)) & 65535u;
                    var below_mask = 0u;
                    if (bit != 0u) {
                        below_mask = (1u << bit) - 1u;
                    }
                    let rank = prefix_before + countOneBits(mask_w & below_mask);
                    w_idx = base + 24u + rank * 2u;
                    rgba_w = s_voxel_pool[w_idx];
                }
            }
            let alpha_u = rgba_w >> 24u;
            if (alpha_u > 0u) {
                let norm_w = s_voxel_pool[w_idx + 1u];
                hit = true;
                hit_rgba = unpack4x8unorm(rgba_w).rgb;
                hit_metallic = f32(255u - alpha_u) / 254.0;
                hit_norm = oct_decode(norm_w & 255u, (norm_w >> 8u) & 255u);
                if (dot(hit_norm, safe_rd) > 0.0) {
                    hit_norm = -hit_norm;
                }
                hit_rough = f32((norm_w >> 16u) & 255u) / 255.0;
                hit_emissive = f32((norm_w >> 24u) & 255u) / 255.0;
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

        if (!hit) {
            discard_brick_fragment();
            return RaymarchedGbufferOutput();
        }

        let p_vox = ro_vox + safe_rd * t_cur;
        let hit_bone = (p_vox - in.pivot_outline.xyz * dims_f);
        let hit_world = (world_mat * vec4<f32>(hit_bone, 1.0)).xyz;
        let world_normal = normalize((world_mat * vec4<f32>(hit_norm, 0.0)).xyz);
        let id_rg = encode_outline_id(u32(in.pivot_outline.w));

        var out: RaymarchedGbufferOutput;
        out.depth = compute_ortho_depth(hit_world);
        out.albedo_emissive = vec4<f32>(hit_rgba, hit_emissive);
        out.normal_ao = vec4<f32>(world_normal * 0.5 + 0.5, 0.04 + hit_metallic * 0.96);
        out.id_mat = vec4<f32>(id_rg.x, id_rg.y, 8.0 / 16.0, hit_rough);
        return out;
    }

    let entry_p = ro_vox + safe_rd * (t_enter + 1e-4);
    var cell = vec3<i32>(floor(entry_p));

    let next_bound = vec3<f32>(
        select(f32(cell.x), f32(cell.x + 1), step_dir.x > 0),
        select(f32(cell.y), f32(cell.y + 1), step_dir.y > 0),
        select(f32(cell.z), f32(cell.z + 1), step_dir.z > 0)
    );
    var t_max = t_enter + (next_bound - entry_p) * inv_rd;

    var t_cur = t_enter;
    var hit_mat = 0u;
    let base_off = in.dims_offset.w;
    let twist = in.deform_params.x;
    let max_steps = min(768, dims_i.x + dims_i.y + dims_i.z + i32(pad * 4.0) + 6);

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
        discard_brick_fragment();
        return RaymarchedGbufferOutput();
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
