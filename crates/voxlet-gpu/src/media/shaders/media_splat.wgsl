// One six-vertex quad per sampled texel, with no CPU particle buffer.
struct Splat {
    @builtin(position) pos: vec4f,
    @location(0) local: vec2f,
    @location(1) @interpolate(flat) color: vec4f,
}

fn noise(key: u32) -> f32 {
    var n = key ^ (key >> 16u);
    n *= 0x7feb352du;
    n ^= n >> 15u;
    n *= 0x846ca68bu;
    return f32(n ^ (n >> 16u)) / 4294967296.0;
}

fn displaced(center: vec2f, key: u32) -> vec2f {
    let t = p.splat.z;
    let amount = p.field.z;
    let radial = center - p.field.xy;
    let r = length(radial);
    let phase = noise(key) * 6.2831853;
    let speed = 0.35 + 0.65 * noise(key + 1u);
    let jitter = vec2f(cos(phase), sin(phase));
    let outward = radial / max(r, 0.001);
    let distance = amount * p.field.w * speed;
    switch p.random.y {
        case 1u: { // Disturb
            let wave = phase + t * 4.0 + r * 0.05;
            return center + distance * vec2f(cos(wave), sin(wave * 1.3));
        }
        case 2u: { // Vortex
            let angle = distance * (1.0 + t) / max(1.0, r);
            let rotated = mat2x2f(cos(angle), sin(angle), -sin(angle), cos(angle)) * radial;
            return p.field.xy + rotated + jitter * distance * 0.18;
        }
        case 3u: { // Reform
            return center + (outward + jitter) * distance * exp(-2.0 * t);
        }
        default: { // Burst
            return center + (outward + 0.65 * jitter) * distance * (1.0 + 0.5 * t);
        }
    }
}

fn splat_rgb(color: vec4f, xy: vec2i) -> vec3f {
    var rgb = decode(color.rgb);
    if p.flags.y != 0u {
        let glow = textureLoad(emission_tex, xy, 0);
        rgb += decode(glow.rgb) * glow.a;
    }
    return rgb;
}

@vertex fn splat_vertex(@builtin(vertex_index) vid: u32) -> Splat {
    let stride = p.flags.w;
    let rect_w = (u32(p.rect.z) - 1u) / stride + 1u;
    let pid = vid / 6u;
    let px = pid % rect_w;
    let py = pid / rect_w;
    let xy = vec2u(px, py) * stride;
    let color = textureLoad(layer_tex, vec2i(xy), 0);
    var alpha = color.a;
    if p.flags.z != 0u {
        let uv = (vec2f(xy) + 0.5) / p.rect.zw;
        alpha *= textureSampleLevel(mask_tex, linear_sampler, uv, 0.0).r;
    }
    if alpha == 0.0 {
        return Splat(vec4f(2.0, 2.0, 0.0, 1.0), vec2f(0.0), vec4f(0.0));
    }
    let corners = array<vec2f, 6>(vec2f(-1,-1),vec2f(1,-1),vec2f(-1,1),
                                  vec2f(-1,1),vec2f(1,-1),vec2f(1,1));
    let local = corners[vid % 6u];
    let center = mat2x2f(p.affine.xy, p.affine.zw) * (p.rect.xy + vec2f(xy) + 0.5) + p.placement.xy;
    let key = (xy.y * u32(p.rect.z) + xy.x) ^ p.random.x;
    let pixel = displaced(center, key) + local * p.splat.x;
    let clip = pixel / p.canvas.xy * vec2f(2.0,-2.0) + vec2f(-1.0,1.0);
    let rgb = splat_rgb(color, vec2i(xy));
    let a = alpha * p.placement.z * p.splat.y;
    return Splat(vec4f(clip, 0.0, 1.0), local, vec4f(rgb * a, a));
}

@fragment fn splat_fragment(in: Splat) -> @location(0) vec4f {
    let k = 12.0;
    return in.color * exp(-0.5 * dot(in.local, in.local) * k);
}

fn dense_sample(color: vec4f, xy: vec2i) -> vec4f {
    let rgb = splat_rgb(color, xy);
    let a = color.a * p.placement.z;
    return vec4f(rgb * a, a);
}

// With aligned centers and radius < 1 each pixel has just one possible
// contributor at weight exp(0). Composite it directly over the lower stack.
@fragment fn splat_dense_aligned_fragment(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let dst = textureLoad(previous, vec2i(pos.xy), 0);
    let src_xy = vec2i(pos.xy) - vec2i(round(p.rect.xy + p.placement.xy));
    if any(src_xy < vec2i(0)) || any(src_xy >= vec2i(p.rect.zw)) { return dst; }
    let color = textureLoad(layer_tex, src_xy, 0);
    if color.a == 0.0 { return dst; }
    let src = dense_sample(color, src_xy);
    return blend_particles(src, dst);
}

// Faithful dense 2D Gaussian particle reconstruction: every active texel emits a
// sub-pixel Gaussian splat accumulated additively in linear Rgba16Float and normalized
// in output_rgba (`linear.rgb / linear.a`), preserving native detail with zero pixelation.
@vertex fn splat_dense_vertex(@builtin(vertex_index) vid: u32) -> Splat {
    let stride = max(p.flags.w, 1u);
    let rect_w = (u32(p.rect.z) - 1u) / stride + 1u;
    let pid = vid / 6u;
    let px = pid % rect_w;
    let py = pid / rect_w;
    let xy = vec2u(px, py) * stride;
    let color = textureLoad(layer_tex, vec2i(xy), 0);
    if color.a == 0.0 {
        return Splat(vec4f(2.0, 2.0, 0.0, 1.0), vec2f(0.0), vec4f(0.0));
    }
    let corners = array<vec2f, 6>(vec2f(-1,-1),vec2f(1,-1),vec2f(-1,1),
                                  vec2f(-1,1),vec2f(1,-1),vec2f(1,1));
    let local = corners[vid % 6u];
    let center = mat2x2f(p.affine.xy, p.affine.zw) * (p.rect.xy + vec2f(xy) + 0.5) + p.placement.xy;
    let pixel = center + local * p.splat.x;
    let clip = pixel / p.canvas.xy * vec2f(2.0,-2.0) + vec2f(-1.0,1.0);
    return Splat(vec4f(clip, 0.0, 1.0), local, dense_sample(color, vec2i(xy)));
}

@fragment fn splat_dense_fragment(in: Splat) -> @location(0) vec4f {
    // Tight sub-pixel Gaussian disc (w=1.0 at center, smooth sub-pixel falloff, zero 1px bleed at radius 0.95).
    let w = exp(-0.5 * dot(in.local, in.local) * 24.0);
    return in.color * w;
}
