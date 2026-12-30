// The first input is the current image. Reduction and both Gaussian passes
// store only coverage, in filterable R16F targets. Pairs of adjacent samples
// are evaluated with one bilinear lookup.
struct Shadow {
    tint: vec4f,
    size: vec2u,
    count: u32,
    last: u32,
    centre: vec4f,
    taps: array<vec4f, 8>,
}
@group(0) @binding(2) var coverage: texture_2d<f32>;
@group(0) @binding(3) var linear: sampler;
@group(0) @binding(4) var<uniform> shadow: Shadow;

fn alpha_at(pos: vec2f, dims: vec2f, rgba: bool) -> f32 {
    let c = textureSampleLevel(scene, linear, pos / dims, 0.);
    return select(c.r, c.a, rgba);
}

@fragment fn half_size(@builtin(position) pos: vec4f) -> @location(0) f32 {
    let size = textureDimensions(scene);
    let dest = max(size / 2u, vec2u(1));
    return alpha_at(pos.xy, vec2f(dest), all(size == shadow.size));
}

fn blur(pos: vec2f, axis: vec2f, rgba: bool) -> f32 {
    let dims = vec2f(textureDimensions(scene));
    let x = dot(pos, axis);
    let remaining = dot(dims, axis) - x;
    var sum = shadow.centre.x * alpha_at(pos, dims, rgba);
    for (var i = 0u; i < shadow.count; i++) {
        let tap = shadow.taps[i].xy;
        let offset = tap.x * axis;
        // Treat the area outside the image as transparent, including
        // partial coverage when only one sample in a pair lies inside.
        let a = alpha_at(pos-offset, dims, rgba) * saturate(x+.5-tap.x);
        let b = alpha_at(pos+offset, dims, rgba) * saturate(remaining+.5-tap.x);
        sum += tap.y * (a+b);
    }
    return sum;
}

@fragment fn across(@builtin(position) pos: vec4f) -> @location(0) f32 {
    return blur(pos.xy, vec2f(1,0), all(textureDimensions(scene) == shadow.size));
}

@fragment fn down(@builtin(position) pos: vec4f) -> @location(0) f32 {
    return blur(pos.xy, vec2f(0,1), false);
}

@fragment fn under(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let uv = pos.xy / vec2f(shadow.size);
    let base = textureLoad(scene, vec2i(pos.xy), 0);
    var rgb = base.rgb;
    if grade.srgb != 0u { rgb = linear_to_srgb(rgb); }
    if grade.premultiplied == 0u { rgb *= base.a; }
    let a = textureSampleLevel(coverage, linear, uv, 0.).r * shadow.tint.a * (1.-base.a);
    var c = vec4f(rgb + shadow.tint.rgb*a, base.a+a);
    if shadow.last != 0u { c *= frame_mask(pos.xy, uv); }
    return present(c);
}
