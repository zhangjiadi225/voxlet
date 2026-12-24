// ============================================================================
// Voxlet Hybrid Pixel Engine — Unified WGSL Shaders
//   1. Sparse Greedy-Meshed World Chunks (Architecture, Rainbow Bridge, Terrain)
//   2. Instanced OBB 3D-DDA Voxel Raymarching (Dynamic Rigged Actors, Boats, Masts)
//   3. Instanced 2.5D Depth-Tested Pixel Cards (Willows, Shop Banners, Foliage)
//   4. Bian River Analytic Water Reflections + Cel-Quantized Palette Lighting + 1px Outlines
// ============================================================================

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

struct GbufferOutput {
    @location(0) albedo_emissive: vec4<f32>,
    @location(1) normal_ao: vec4<f32>,
    @location(2) id_mat: vec4<f32>,
};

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
    let safe_idx = min(slot_idx, 255u);
    return s_palette[safe_idx];
}

fn compute_ortho_depth(world_pos: vec3<f32>) -> f32 {
    let d = dot(world_pos - u_cam.cam_origin.xyz, u_cam.cam_forward.xyz) / u_cam.cam_origin.w;
    return clamp(d, 0.0001, 0.9999);
}

// ----------------------------------------------------------------------------
// Pass 1A: Sparse World Chunk Greedy Mesh Shader
// ----------------------------------------------------------------------------

struct ChunkVsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) ao: f32,
    @location(3) palette_index: u32,
    @location(4) outline_group: u32,
};

struct ChunkVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) ao: f32,
    @location(3) @interpolate(flat) palette_index: u32,
    @location(4) @interpolate(flat) outline_group: u32,
};

@vertex
fn vs_chunk(in: ChunkVsIn) -> ChunkVsOut {
    var out: ChunkVsOut;
    out.world_pos = in.position;
    out.clip_pos = u_cam.view_proj * vec4<f32>(in.position, 1.0);
    out.normal = in.normal;
    out.ao = in.ao;
    out.palette_index = in.palette_index;
    out.outline_group = in.outline_group;
    return out;
}

@fragment
fn fs_chunk(in: ChunkVsOut) -> RaymarchedGbufferOutput {
    let slot = resolve_material_color(in.palette_index);
    let base_col = mix(slot.day_rgba.rgb, slot.night_rgba.rgb, u_cam.viewport_time.w * 0.55);
    let id_rg = encode_outline_id(in.outline_group);

    var out: RaymarchedGbufferOutput;
    out.depth = compute_ortho_depth(in.world_pos);
    out.albedo_emissive = vec4<f32>(base_col, slot.params.x);
    out.normal_ao = vec4<f32>(normalize(in.normal) * 0.5 + 0.5, in.ao);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, slot.params.w / 16.0, slot.params.y);
    return out;
}

// ----------------------------------------------------------------------------
// Pass 1B: Instanced OBB 3D-DDA Voxel Raymarching Shader
// ----------------------------------------------------------------------------

struct BrickInstanceIn {
    @location(1) w_col0: vec4<f32>,
    @location(2) w_col1: vec4<f32>,
    @location(3) w_col2: vec4<f32>,
    @location(4) w_col3: vec4<f32>,
    @location(5) inv_col0: vec4<f32>,
    @location(6) inv_col1: vec4<f32>,
    @location(7) inv_col2: vec4<f32>,
    @location(8) inv_col3: vec4<f32>,
    @location(9) dims_offset: vec4<u32>,  // x=W, y=D, z=H, w=byte_offset_in_voxel_pool
    @location(10) pivot_outline: vec4<f32>, // xyz=pivot, w=f32(outline_group)
    @location(11) deform_params: vec4<f32>, // x=twist_yaw, y=bend, z=pad_margin, w=0
    @location(12) remap_packed: vec2<u32>,  // x=(to1<<24)|(from1<<16)|(to0<<8)|from0, y=pair2/3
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

fn read_pool_byte(byte_idx: u32) -> u32 {
    let word = s_voxel_pool[byte_idx >> 2u];
    let shift = (byte_idx & 3u) * 8u;
    return (word >> shift) & 255u;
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

    // Reconstruct exact orthographic world ray for this virtual pixel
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

    // Determine initial entry face normal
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

    // Dynamic brick self-ambient-occlusion around the hit face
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

// ----------------------------------------------------------------------------
// Pass 1C: Instanced 2.5D Depth-Tested Pixel Cards & GPU Wind Field
// ----------------------------------------------------------------------------

struct CardInstanceIn {
    @location(1) anchor_yaw: vec4<f32>,    // xyz = world anchor, w = yaw
    @location(2) size_pivot: vec4<f32>,    // xy = size_voxels, zw = pivot_uv
    @location(3) tex_meta: vec4<u32>,      // x = width, y = height, z = byte_offset_in_pool, w = (outline_grp << 8) | facing_mode
    @location(4) wind_pitch: vec4<f32>,    // x = wind_phase, y = wind_amp, z = pitch, w = 0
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
    let facing = inst.tex_meta.w & 255u;
    let size = inst.size_pivot.xy;
    let piv = inst.size_pivot.zw;
    let local_xy = (quad_uv - piv) * size;

    // Stepped 12Hz pixel-art wind tick
    let stepped_t = floor(u_cam.viewport_time.z * 12.0) / 12.0;
    let wind_amp = inst.wind_pitch.y * u_cam.wind_params.z;

    var right_dir = vec3<f32>(cos(inst.anchor_yaw.w), sin(inst.anchor_yaw.w), 0.0);
    var up_dir = vec3<f32>(0.0, 0.0, 1.0);
    var normal = vec3<f32>(-sin(inst.anchor_yaw.w), cos(inst.anchor_yaw.w), 0.0);

    if (facing == 0u) {
        // CameraBillboardYaw: faces camera horizontally while standing upright
        right_dir = normalize(vec3<f32>(u_cam.cam_right.xy, 0.0));
        normal = normalize(vec3<f32>(-u_cam.cam_forward.xy, 0.35));
    }

    var sway_offset = vec3<f32>(0.0);
    if (facing == 2u) {
        // HangingBanner (top-hinged willow frond or tavern `新酒` cloth flag): hang_factor = 1.0 at bottom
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
    let mat_idx = read_pool_byte(in.tex_meta.z + u32(ty * w + tx));
    if (mat_idx == 0u) {
        discard;
    }

    let slot = resolve_material_color(mat_idx);
    let base_col = mix(slot.day_rgba.rgb, slot.night_rgba.rgb, u_cam.viewport_time.w * 0.55);
    let outline_grp = in.tex_meta.w >> 8u;
    let id_rg = encode_outline_id(outline_grp);

    var out: RaymarchedGbufferOutput;
    out.depth = compute_ortho_depth(in.world_pos);
    out.albedo_emissive = vec4<f32>(base_col, slot.params.x);
    out.normal_ao = vec4<f32>(normalize(in.world_normal) * 0.5 + 0.5, 0.92);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, slot.params.w / 16.0, slot.params.y);
    return out;
}

// ----------------------------------------------------------------------------
// Pass 2: Fullscreen Bian River Water Reflections + Cel Palette Lighting + 1px Outlines
// ----------------------------------------------------------------------------

@group(1) @binding(0) var t_albedo: texture_2d<f32>;
@group(1) @binding(1) var t_normal_ao: texture_2d<f32>;
@group(1) @binding(2) var t_id_mat: texture_2d<f32>;
@group(1) @binding(3) var t_depth: texture_depth_2d;

struct FsQuadOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> FsQuadOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0)
    );
    let p = pos[vid];
    var out: FsQuadOut;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn decode_group_id(rg: vec2<f32>) -> i32 {
    let lo = i32(round(rg.x * 255.0));
    let hi = i32(round(rg.y * 255.0));
    return (hi << 8) | lo;
}

fn bayer2x2(px: vec2<i32>) -> f32 {
    let x = px.x & 1;
    let y = px.y & 1;
    let idx = y * 2 + x;
    if (idx == 0) { return -0.06; }
    if (idx == 1) { return  0.04; }
    if (idx == 2) { return  0.07; }
    return -0.03;
}

fn hash21(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453123);
}

fn reconstruct_world_pos(px: vec2<i32>, raw_depth: f32) -> vec3<f32> {
    let ndc_x = ((f32(px.x) + 0.5) / u_cam.viewport_time.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - ((f32(px.y) + 0.5) / u_cam.viewport_time.y) * 2.0;
    let ro = u_cam.cam_origin.xyz
        + u_cam.cam_right.xyz * (ndc_x * u_cam.cam_right.w)
        + u_cam.cam_up.xyz * (ndc_y * u_cam.cam_up.w);
    return ro + u_cam.cam_forward.xyz * (raw_depth * u_cam.cam_origin.w);
}

fn shade_pixel_lit(albedo: vec3<f32>, emissive: f32, normal: vec3<f32>, ao: f32, world_pos: vec3<f32>, px: vec2<i32>) -> vec3<f32> {
    let night = u_cam.viewport_time.w;
    let sun_dir = normalize(mix(vec3<f32>(-0.48, -0.52, 0.71), vec3<f32>(0.35, -0.45, 0.82), night));
    let ndotl = max(0.0, dot(normal, sun_dir));
    let dither = bayer2x2(px);

    // Quantize directional light + AO into crisp 4-band pixel-art cel ramps
    let raw_lit = (0.48 + 0.56 * ndotl) * ao + dither * 0.35;
    var cel = 1.0;
    if (raw_lit < 0.44) {
        cel = 0.56;
    } else if (raw_lit < 0.66) {
        cel = 0.76;
    } else if (raw_lit < 0.88) {
        cel = 0.94;
    } else {
        cel = 1.08;
    }

    let ambient_tint = mix(
        vec3<f32>(1.03, 0.98, 0.90), // Warm Song Dynasty aged-silk daylight
        vec3<f32>(0.30, 0.38, 0.62), // Cool Bianjing moonlit night
        night
    );

    var lit_rgb = albedo * ambient_tint * cel;

    // Multi-lantern warm cel-quantized point lights (evaluated when dusk/night > 0.02)
    let light_cnt = i32(u_cam.wind_params.w);
    if (night > 0.02 && light_cnt > 0) {
        let lantern_boost = mix(0.22, 1.35, night);
        var lantern_acc = vec3<f32>(0.0);
        for (var li = 0; li < light_cnt; li = li + 1) {
            let l = s_lights[li];
            let to_l = l.pos_radius.xyz - world_pos;
            let dist = length(to_l);
            if (dist < l.pos_radius.w) {
                let att = clamp(1.0 - dist / l.pos_radius.w, 0.0, 1.0);
                let l_dir = to_l / max(dist, 0.001);
                let facing = 0.35 + 0.65 * max(0.0, dot(normal, l_dir));
                let q_att = floor((att * att * facing + dither * 0.15) * 4.0) / 4.0;
                lantern_acc += l.color_intensity.rgb * (max(0.0, q_att) * l.color_intensity.w * lantern_boost);
            }
        }
        lit_rgb += albedo * lantern_acc + lantern_acc * 0.20;
    }

    if (emissive > 0.02) {
        let glow = mix(0.45, 1.30, night) * emissive;
        lit_rgb = mix(lit_rgb, albedo * (1.15 + glow * 0.45), clamp(emissive * 0.9, 0.0, 1.0));
    }

    return clamp(lit_rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_composite(in: FsQuadOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(i32(u_cam.viewport_time.x), i32(u_cam.viewport_time.y));
    let px = clamp(vec2<i32>(in.clip_pos.xy), vec2<i32>(0), dims - vec2<i32>(1));
    let night = u_cam.viewport_time.w;

    let raw_depth = textureLoad(t_depth, px, 0);
    let alb = textureLoad(t_albedo, px, 0);
    let nao = textureLoad(t_normal_ao, px, 0);
    let idm = textureLoad(t_id_mat, px, 0);

    // Silk-scroll background with subtle woven silk grain (`绢本纹理`)
    let silk_base = mix(u_cam.silk_day.rgb, u_cam.silk_night.rgb, night);
    let grain = (hash21(vec2<f32>(px)) - 0.5) * 0.018
              + (sin(f32(px.y) * 1.57) * cos(f32(px.x) * 1.57)) * 0.008;
    var final_rgb = clamp(silk_base + vec3<f32>(grain), vec3<f32>(0.0), vec3<f32>(1.0));

    let has_geo = raw_depth < 0.9995 && nao.a > 0.01;
    var effective_depth = raw_depth;
    var center_group = select(0, decode_group_id(idm.xy), has_geo);
    var center_normal = normalize(nao.xyz * 2.0 - 1.0);

    if (has_geo) {
        let wpos = reconstruct_world_pos(px, raw_depth);
        final_rgb = shade_pixel_lit(alb.rgb, alb.a, center_normal, nao.a, wpos, px);
    }

    // Analytic Bian River Pixel Water + Hull/Pier Foam + Planar Screen-Space Pixel Reflection!
    if (u_cam.water_params.w > 0.5 && abs(u_cam.cam_forward.z) > 1e-4) {
        let ndc_x = ((f32(px.x) + 0.5) / u_cam.viewport_time.x) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((f32(px.y) + 0.5) / u_cam.viewport_time.y) * 2.0;
        let ro = u_cam.cam_origin.xyz
            + u_cam.cam_right.xyz * (ndc_x * u_cam.cam_right.w)
            + u_cam.cam_up.xyz * (ndc_y * u_cam.cam_up.w);
        let t_water = (u_cam.water_params.x - ro.z) / u_cam.cam_forward.z;
        let water_depth_norm = t_water / u_cam.cam_origin.w;

        if (water_depth_norm > 0.0001 && water_depth_norm < raw_depth) {
            let wp = ro + u_cam.cam_forward.xyz * t_water;
            if (wp.x >= u_cam.water_bounds.x && wp.x <= u_cam.water_bounds.y &&
                wp.y >= u_cam.water_bounds.z && wp.y <= u_cam.water_bounds.w) {

                let submerged_dz = select(
                    8.0,
                    (raw_depth - water_depth_norm) * u_cam.cam_origin.w * abs(u_cam.cam_forward.z),
                    has_geo
                );

                // Stepped 10Hz flow-map pixel ripples
                let tick_t = floor(u_cam.viewport_time.z * 10.0) / 10.0;
                let flow_uv = floor((wp.xy - u_cam.water_params.yz * tick_t * 5.5) * 0.85);
                let wave1 = sin(flow_uv.x * 0.45 + flow_uv.y * 0.95 + tick_t * 2.6);
                let wave2 = cos(flow_uv.x * 0.85 - flow_uv.y * 0.55 - tick_t * 1.9);
                let ripple = wave1 * 0.55 + wave2 * 0.45;

                let shallow_t = clamp(1.0 - submerged_dz / 5.5, 0.0, 1.0);
                var water_col = mix(u_cam.water_deep.rgb, u_cam.water_shallow.rgb, shallow_t);
                water_col *= mix(vec3<f32>(1.0), vec3<f32>(0.24, 0.32, 0.52), night);

                if (has_geo && submerged_dz < 4.5) {
                    // Subtle refraction of submerged riverbed & stone embankments
                    water_col = mix(final_rgb * 0.72, water_col, clamp(0.48 + submerged_dz * 0.12, 0.45, 0.92));
                }

                // Planar Screen-Space Pixel Reflection (Rainbow Bridge arch, lowering mast, lanterns, willows!)
                let wpp = u_cam.cam_forward.w;
                let cos_pitch = max(0.25, u_cam.cam_up.z);
                // Search upward in screen pixels for geometry above `water_surface_z` matching reflected height
                var refl_rgb = vec3<f32>(0.0);
                var refl_hit = 0.0;
                let ripple_shift = i32(round(ripple * 1.6));
                for (var step_i = 1; step_i <= 18; step_i = step_i + 1) {
                    let dy_px = step_i * 3;
                    let r_px = vec2<i32>(clamp(px.x + ripple_shift, 0, dims.x - 1), px.y - dy_px);
                    if (r_px.y < 0) { break; }
                    let r_d = textureLoad(t_depth, r_px, 0);
                    if (r_d < 0.999) {
                        let r_wpos = reconstruct_world_pos(r_px, r_d);
                        let h_above = r_wpos.z - u_cam.water_params.x;
                        let expected_dy = i32(round((2.0 * h_above * cos_pitch) / max(wpp, 0.01)));
                        if (h_above > 0.6 && abs(expected_dy - dy_px) <= 6) {
                            let r_alb = textureLoad(t_albedo, r_px, 0);
                            let r_nao = textureLoad(t_normal_ao, r_px, 0);
                            let r_norm = normalize(r_nao.xyz * 2.0 - 1.0);
                            refl_rgb = shade_pixel_lit(r_alb.rgb, r_alb.a, r_norm, r_nao.a, r_wpos, r_px);
                            refl_hit = clamp(1.0 - f32(dy_px) / 62.0, 0.18, 0.85);
                            // Lantern & window emissive reflections glow stronger on night river!
                            if (r_alb.a > 0.2) {
                                refl_hit = min(0.95, refl_hit + night * 0.45);
                            }
                            break;
                        }
                    }
                }
                if (refl_hit > 0.01) {
                    water_col = mix(water_col, refl_rgb * 0.88, refl_hit * 0.46);
                }

                // Crisp stepped pixel ripple highlights & hull/pier contact whitewater foam!
                let foam_band = submerged_dz < (1.25 + ripple * 0.35);
                if (foam_band) {
                    let foam_col = mix(u_cam.water_foam.rgb, u_cam.water_foam.rgb * vec3<f32>(0.45, 0.55, 0.78), night);
                    water_col = mix(water_col, foam_col, 0.78);
                } else if (ripple > 0.68) {
                    water_col += mix(vec3<f32>(0.10, 0.11, 0.09), vec3<f32>(0.05, 0.08, 0.14), night);
                }

                final_rgb = clamp(water_col, vec3<f32>(0.0), vec3<f32>(1.0));
                effective_depth = water_depth_norm;
                center_group = 0;
                center_normal = vec3<f32>(0.0, 0.0, 1.0);
            }
        }
    }

    // Fullscreen Single-Pass Crisp 1px Pixel Outline (Foreground Silhouette + Subtle Voxel Ridge)
    if (center_group > 1) {
        let offsets = array<vec2<i32>, 4>(
            vec2<i32>(-1, 0),
            vec2<i32>( 1, 0),
            vec2<i32>( 0, -1),
            vec2<i32>( 0,  1)
        );
        var is_silhouette = false;
        var is_crease = false;
        let depth_thresh = 2.4 / u_cam.cam_origin.w;

        for (var oi = 0; oi < 4; oi = oi + 1) {
            let npx = clamp(px + offsets[oi], vec2<i32>(0), dims - vec2<i32>(1));
            let nd = textureLoad(t_depth, npx, 0);
            let nidm = textureLoad(t_id_mat, npx, 0);
            let nnao = textureLoad(t_normal_ao, npx, 0);
            let n_has = nd < 0.9995 && nnao.a > 0.01;
            let n_grp = select(0, decode_group_id(nidm.xy), n_has);

            // Draw dark 1px ink outline strictly on the closer foreground object edge
            if (n_grp != center_group && effective_depth < nd - 0.0002) {
                is_silhouette = true;
                break;
            }
            if (effective_depth < nd - depth_thresh) {
                is_silhouette = true;
                break;
            }
            if (n_grp == center_group && abs(effective_depth - nd) < depth_thresh * 0.5) {
                let n_norm = normalize(nnao.xyz * 2.0 - 1.0);
                if (dot(center_normal, n_norm) < 0.45 && center_normal.z > n_norm.z + 0.2) {
                    is_crease = true;
                }
            }
        }

        if (is_silhouette) {
            let ink_outline = mix(
                vec3<f32>(0.13, 0.10, 0.09), // Song Dynasty warm sepia-ink outline
                vec3<f32>(0.04, 0.05, 0.10), // Night deep ink outline
                night
            );
            final_rgb = mix(final_rgb, ink_outline, 0.86);
        } else if (is_crease) {
            final_rgb = clamp(final_rgb * 1.08, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }

    return vec4<f32>(final_rgb, 1.0);
}

// ----------------------------------------------------------------------------
// Pass 3: Nearest-Neighbor Crisp Pixel Upscale Blit to Presentation Surface
// ----------------------------------------------------------------------------

@group(0) @binding(0) var t_lowres: texture_2d<f32>;
@group(0) @binding(1) var s_nearest: sampler;

@fragment
fn fs_blit(in: FsQuadOut) -> @location(0) vec4<f32> {
    return textureSample(t_lowres, s_nearest, in.uv);
}
