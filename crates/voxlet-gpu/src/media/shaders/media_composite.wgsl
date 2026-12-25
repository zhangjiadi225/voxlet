// Input planes contain straight, transfer-encoded RGB. All intermediate targets
// contain linear premultiplied RGBA. Only the final pass returns to straight RGB.
struct Params {
    canvas: vec4f, // width, height, BT.709, checkerboard
    rect: vec4f,
    affine: vec4f,
    placement: vec4f, // translation, opacity, mix
    flags: vec4u, // blend, emission, mask, stride
    backdrop: vec4f,
    field: vec4f, // origin, amount, displacement
    splat: vec4f, // radius, opacity, elapsed seconds, unused
    random: vec4u, // seed, effect
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var layer_tex: texture_2d<f32>;
@group(0) @binding(2) var previous: texture_2d<f32>;
@group(0) @binding(3) var emission_tex: texture_2d<f32>;
@group(0) @binding(4) var linear_sampler: sampler;
@group(0) @binding(5) var mask_tex: texture_2d<f32>;

fn decode(c: vec3f) -> vec3f {
    if p.canvas.z != 0.0 {
        return select(pow((c + 0.099) / 1.099, vec3f(1.0 / 0.45)), c / 4.5, c < vec3f(0.081));
    }
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn encode(c: vec3f) -> vec3f {
    if p.canvas.z != 0.0 {
        return select(1.099 * pow(c, vec3f(0.45)) - 0.099, c * 4.5, c < vec3f(0.018));
    }
    return select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

fn premul(c: vec4f, opacity: f32) -> vec4f {
    let a = c.a * opacity;
    return vec4f(decode(c.rgb) * a, a);
}

fn blend(src: vec4f, dst: vec4f) -> vec4f {
    if p.flags.x == 1u {
        return vec4f(dst.rgb + src.rgb, min(1.0, src.a + dst.a));
    }
    if p.flags.x == 2u {
        let overlap = saturate(src.rgb) * saturate(dst.rgb);
        return vec4f(src.rgb + dst.rgb - overlap, src.a + dst.a * (1.0 - src.a));
    }
    return src + dst * (1.0 - src.a);
}

@vertex fn full(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
}

@fragment fn background(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    if p.canvas.w > 0.0 {
        let cell = vec2u(pos.xy) / 12u;
        let shade = select(0.65, 0.85, ((cell.x + cell.y) & 1u) != 0u);
        return premul(vec4f(vec3f(shade), 1.0), 1.0);
    }
    return premul(p.backdrop, 1.0);
}

// Bilinear interpolation of straight encoded samples introduces colored fringes
// from transparent texels. Decode each covered texel first, including edge taps.
fn sample_linear(center: vec2f) -> vec4f {
    if any(center < vec2f(0.0)) || any(center >= p.rect.zw) { return vec4f(0.0); }
    let uv = center / p.rect.zw;
    let color = textureSampleLevel(layer_tex, linear_sampler, uv, 0.0);
    var src = premul(color, p.placement.z);
    if p.flags.y != 0u {
        let glow = textureSampleLevel(emission_tex, linear_sampler, uv, 0.0);
        src += vec4f(premul(glow, p.placement.z).rgb, 0.0);
    }
    return src;
}

@fragment fn layer(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let dst = textureLoad(previous, vec2i(pos.xy), 0);
    let m = p.affine;
    let det = m.x * m.w - m.y * m.z;
    if det == 0.0 { return dst; }
    // Fragment centers are already at half-integer positions in canvas space.
    let inv = mat2x2f(m.w, -m.y, -m.z, m.x);
    let local = inv * (pos.xy - p.placement.xy) / det - p.rect.xy;
    if any(local <= vec2f(-0.5)) || any(local >= p.rect.zw + 0.5) { return dst; }
    let f = fract(local - 0.5);
    let center = local - f;
    let first = sample_linear(center);
    if all(f == vec2f(0.0)) { return blend(first, dst); }
    let top = mix(first, sample_linear(center + vec2f(1.0, 0.0)), f.x);
    let bottom = mix(sample_linear(center + vec2f(0.0, 1.0)), sample_linear(center + 1.0), f.x);
    let src = mix(top, bottom, f.y);
    return blend(src, dst);
}

fn blend_particles(sample: vec4f, dst: vec4f) -> vec4f {
    var src = sample;
    if src.a > 1.0 {
        src = vec4f(src.rgb / src.a, 1.0);
    }
    return blend(src, dst);
}

@fragment fn particles(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let ij = vec2i(pos.xy);
    return blend_particles(textureLoad(layer_tex, ij, 0), textureLoad(previous, ij, 0));
}

fn candidates(ij: vec2i) -> vec4f {
    return mix(textureLoad(layer_tex, ij, 0), textureLoad(previous, ij, 0), p.placement.w);
}

@fragment fn resolve(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return candidates(vec2i(pos.xy));
}

@fragment fn output_rgba(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let linear = candidates(vec2i(pos.xy));
    if linear.a == 0.0 { return vec4f(0.0); }
    return vec4f(encode(saturate(linear.rgb / linear.a)), saturate(linear.a));
}
