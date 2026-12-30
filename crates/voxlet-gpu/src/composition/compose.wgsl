@group(0) @binding(0) var t_source: texture_2d<f32>;
@group(0) @binding(1) var s_linear: sampler;
@group(0) @binding(2) var s_nearest: sampler;

struct QuadInput {
    @location(0) dest: vec4<f32>,
    @location(1) source: vec4<f32>,
    @location(2) tint: vec4<f32>,
    @location(3) placement: vec4<f32>,
    @location(4) style: vec4<f32>,
    @location(5) grad_mid: vec4<f32>,
    @location(6) grad_end: vec4<f32>,
    @location(7) mask: vec4<f32>,
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv_local: vec4<f32>,
    @location(1) @interpolate(flat) tint: vec4<f32>,
    @location(2) @interpolate(flat) grad_mid: vec4<f32>,
    @location(3) @interpolate(flat) grad_end: vec4<f32>,
    @location(4) @interpolate(flat) params: vec4<f32>,
    @location(5) @interpolate(flat) mask: vec4<f32>,
    @location(6) @interpolate(flat) cells: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, quad: QuadInput) -> VertexOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let local = corners[vertex_index];
    var offset = local * quad.dest.zw;
    if (quad.placement.z != 0.0) {
        let aspect = quad.placement.w;
        let c = cos(quad.placement.z);
        let s = sin(quad.placement.z);
        let px = offset.x * aspect;
        let py = offset.y;
        offset = vec2<f32>((px * c - py * s) / aspect, px * s + py * c);
    }
    let pos = quad.dest.xy + offset;
    let ndc = vec2<f32>(pos.x * 2.0 - 1.0, 1.0 - pos.y * 2.0);
    let uv = quad.source.xy + local * quad.source.zw;

    var out: VertexOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.uv_local = vec4<f32>(uv, local);
    out.tint = quad.tint;
    out.grad_mid = quad.grad_mid;
    out.grad_end = quad.grad_end;
    out.params = vec4<f32>(
        select(0.0, 1.0, quad.placement.x != 0.0),
        quad.style.x,
        quad.style.y,
        quad.style.z,
    );
    out.mask = quad.mask;
    out.cells = vec2f(quad.style.w,quad.mask.w);
    return out;
}

fn eval_tint(
    local: vec2<f32>,
    tint: vec4<f32>,
    grad_mid: vec4<f32>,
    grad_end: vec4<f32>,
    grad_mode_f: f32,
    stop_f: f32,
) -> vec4<f32> {
    let grad_mode = u32(grad_mode_f + 0.5);
    if (grad_mode == 0u) {
        return tint;
    }
    var t: f32;
    if (grad_mode == 1u) {
        t = saturate(local.y);
    } else if (grad_mode == 2u) {
        t = saturate(length((local - vec2<f32>(0.5, 0.5)) * 2.0));
    } else {
        t = saturate(local.x);
    }
    let stop = saturate(stop_f);
    if (t < stop) {
        return mix(tint, grad_mid, saturate(t / stop));
    } else if (t > stop) {
        return mix(grad_mid, grad_end, saturate((t - stop) / (1.0 - stop)));
    } else {
        return grad_mid;
    }
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Use explicit LOD 0 because branching on flat per-instance attributes is
    // non-uniform in WGSL, and managed textures always have a single mip level.
    var texel = vec4<f32>(1.0);
    if (in.params.x > 0.5) {
        var uv = in.uv_local.xy;
        if any(uv < vec2f(0.)) || any(uv > vec2f(1.)) { discard; }
        if all(in.cells > vec2f(0.)) {
            uv = (floor(uv * in.cells) + .5) / in.cells;
        }
        if (in.params.y > 0.5) {
            texel = textureSampleLevel(t_source, s_nearest, uv, 0.0);
        } else {
            texel = textureSampleLevel(t_source, s_linear, uv, 0.0);
        }
    }

    let mask_mode = u32(in.mask.x + 0.5);
    if (mask_mode != 0u) {
        // 16-bit timing keeps long transitions sub-frame accurate.
        let start = select(texel.r, (texel.r * 256. + texel.g) / 257., mask_mode >= 3u);
        let time = in.mask.y;
        let end = start + in.mask.z;
        var m: f32;
        if (end > start) {
            m = smoothstep(start, end, time);
        } else {
            m = step(start, time);
        }
        if (mask_mode == 2u || mask_mode == 4u) {
            m = 1.0 - m;
        }
        texel = vec4<f32>(m);
    }

    let tint = eval_tint(
        in.uv_local.zw,
        in.tint,
        in.grad_mid,
        in.grad_end,
        in.params.z,
        in.params.w,
    );
    let tint_premul = vec4<f32>(tint.rgb * tint.a, tint.a);
    return texel * tint_premul;
}
