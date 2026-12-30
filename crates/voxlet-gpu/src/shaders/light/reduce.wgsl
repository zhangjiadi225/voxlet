@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;

@vertex fn full(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
}

@fragment fn reduce(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let size = vec2f(max(textureDimensions(source) >> vec2u(1u), vec2u(1u)));
    return textureSampleLevel(source, linear, p.xy / size, 0.);
}
