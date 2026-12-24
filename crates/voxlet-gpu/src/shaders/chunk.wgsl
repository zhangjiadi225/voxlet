// Pass 1A: Sparse World Chunk Greedy Mesh Shader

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
