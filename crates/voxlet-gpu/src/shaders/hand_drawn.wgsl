// A single unlit drawing. Source and result use straight sRGB. Coverage and
// composition are evaluated before rounding, in premultiplied linear light.
struct Params {
    size: vec2f,
    offset: vec2f,
    background: vec4f,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var drawing: texture_2d<f32>;

@vertex fn full(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
}

fn premultiply(color: vec4f) -> vec4f {
    return vec4f(srgb_to_linear(color.rgb) * color.a, color.a);
}

// Integrate the complete source footprint when shrinking. For subpixel
// placement at 1:1 the unit square produces bilinear weights. Off-canvas
// samples contribute transparent black, never a stretched edge texel.
fn coverage(pos: vec2f) -> vec4f {
    let dim = textureDimensions(drawing);
    let step = vec2f(dim) / p.size;
    let span = max(vec2f(1.0), step);
    let center = (pos - p.offset) * step;
    let lo = center - 0.5 * span;
    let hi = center + 0.5 * span;
    let start = max(vec2i(0), vec2i(floor(lo)));
    let end = min(vec2i(dim), vec2i(ceil(hi)));
    var sum = vec4f(0.0);
    for (var y = start.y; y < end.y; y++) {
        var row = vec4f(0.0);
        for (var x = start.x; x < end.x; x++) {
            let w = min(hi.x, f32(x + 1)) - max(lo.x, f32(x));
            row += premultiply(textureLoad(drawing, vec2i(x, y), 0)) * w;
        }
        sum += row * (min(hi.y, f32(y + 1)) - max(lo.y, f32(y)));
    }
    return sum / (span.x * span.y);
}

@fragment fn proof(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let src = coverage(pos.xy);
    let dst = src + premultiply(p.background) * (1.0 - src.a);
    if dst.a < 0.5 / 255.0 { return vec4f(0.0); }
    return vec4f(linear_to_srgb(saturate(dst.rgb / dst.a)), dst.a);
}
