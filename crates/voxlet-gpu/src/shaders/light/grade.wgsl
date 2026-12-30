// The source is the actual composed output, including any live drawing layers.
struct Grade {
    contrast: f32,
    saturation: f32,
    brightness: f32,
    sepia: f32,
    premultiplied: u32,
    srgb: u32,
    shadows: u32,
    padding: u32,
    feather: vec4f,
    frame_feather: vec4f,
    crop: vec4f,
}
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var<uniform> grade: Grade;

@vertex fn full(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
}

fn graded(xy: vec2f, expose_first: bool) -> vec4f {
    let raw = textureLoad(scene, vec2i(xy), 0);
    if raw.a == 0. { return vec4f(0.); }
    var c = raw.rgb;
    if grade.srgb != 0u { c = linear_to_srgb(c); }
    if grade.premultiplied != 0u { c = saturate(c / raw.a); }
    if expose_first { c = saturate(c * grade.brightness); }
    c = saturate((c - .5) * grade.contrast + .5);
    let luma = dot(c, vec3f(.213, .715, .072));
    c = saturate(mix(vec3f(luma), c, grade.saturation));
    if !expose_first { c = saturate(c * grade.brightness); }
    let toned = vec3f(dot(c,vec3f(.393,.769,.189)),
                      dot(c,vec3f(.349,.686,.168)),
                      dot(c,vec3f(.272,.534,.131)));
    return vec4f(saturate(mix(c, toned, grade.sepia)) * raw.a, raw.a);
}

fn present(c: vec4f) -> vec4f {
    var rgb = c.rgb;
    if grade.premultiplied == 0u && c.a > 0. { rgb /= c.a; }
    if grade.srgb != 0u { rgb = srgb_to_linear(rgb); }
    return vec4f(rgb, c.a);
}

fn edge_mask(uv: vec2f, widths: vec4f) -> f32 {
    let ramps = saturate(vec4f(uv, 1.-uv) / max(vec4f(1e-8), widths));
    return ramps.x * ramps.y * ramps.z * ramps.w;
}

fn frame_mask(xy: vec2f, uv: vec2f) -> f32 {
    // Use the exact covered area for subpixel crops such as a moving sill.
    let dims = vec2f(textureDimensions(scene));
    let lo = max(xy-.5, grade.crop.xy * dims);
    let hi = min(xy+.5, (grade.crop.xy+grade.crop.zw) * dims);
    let covered = saturate(hi-lo);
    return covered.x * covered.y * edge_mask(uv, grade.frame_feather);
}

fn finish(xy: vec2f, c: vec4f) -> vec4f {
    let uv = xy / vec2f(textureDimensions(scene));
    var mask = edge_mask(uv, grade.feather);
    if grade.shadows == 0u { mask *= frame_mask(xy, uv); }
    return present(c * mask);
}

@fragment fn color_grade(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return finish(pos.xy, graded(pos.xy, false));
}
