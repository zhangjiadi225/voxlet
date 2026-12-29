struct Quad {
    x: vec4f,
    y: vec4f,
    tile: vec4u,
}
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) pixel: vec2f,
    @location(1) @interpolate(flat) tile: vec4u,
}
@group(0) @binding(0) var<storage, read> quads: array<Quad>;
@group(0) @binding(1) var<storage, read> pool: array<u32>;

@vertex fn quad(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> Vertex {
    let q = quads[i];
    let corners = array<vec2f, 6>(vec2f(0,0), vec2f(1,0), vec2f(0,1),
                                 vec2f(0,1), vec2f(1,0), vec2f(1,1));
    // Include one transparent border texel for the filter footprint.
    let pixel = corners[v] * (vec2f(q.tile.yz) + 2.0) - 1.0;
    let p = vec3f(pixel, 1.0);
    return Vertex(vec4f(dot(q.x.xyz,p), dot(q.y.xyz,p), 0.0, 1.0), pixel, q.tile);
}

fn premul(c: vec4f) -> vec4f {
    return vec4f(srgb_to_linear(c.rgb) * c.a, c.a);
}

fn texel(tile: vec4u, xy: vec2i) -> vec4f {
    if any(xy < vec2i(0)) || any(xy >= vec2i(tile.yz)) { return vec4f(0); }
    return premul(unpack4x8unorm(pool[tile.x + u32(xy.y)*tile.y + u32(xy.x)]));
}

fn sample_tile(tile: vec4u, pixel: vec2f) -> vec4f {
    let uv = pixel - 0.5;
    let center = round(uv);
    if tile.w == 0u || all(abs(uv-center) < vec2f(0.001)) {
        return texel(tile, vec2i(floor(pixel)));
    }
    let a = vec2i(floor(uv));
    let f = fract(uv);
    return mix(mix(texel(tile, a), texel(tile, a+vec2i(1,0)), f.x),
               mix(texel(tile, a+vec2i(0,1)), texel(tile, a+vec2i(1,1)), f.x), f.y);
}

@fragment fn paint(v: Vertex) -> @location(0) vec4f {
    return sample_tile(v.tile, v.pixel);
}

struct Control {
    mask: Quad,
    bend: vec2f,
    mask_card: u32,
    padding: u32,
}
@group(0) @binding(6) var<storage, read> controls: array<Control>;

@fragment fn paint_controlled(v: Vertex) -> @location(0) vec4f {
    let slot = v.tile.w >> 1u;
    if slot == 0u { return sample_tile(v.tile, v.pixel); }
    let control = controls[slot - 1u];
    var opacity = 1.0;
    let mask = control.mask;
    if mask.tile.y != 0u {
        // Masks stay in their own pose. Transform the displayed point before
        // pulling the consumer's pixel back through its local control mesh.
        let p = vec3f(v.pixel, 1.0);
        let m = vec2f(dot(mask.x.xyz, p), dot(mask.y.xyz, p));
        if any(m <= vec2f(-0.5)) || any(m >= vec2f(mask.tile.yz) + 0.5) { return vec4f(0); }
        opacity = sample_tile(mask.tile, m).a;
        if opacity == 0.0 { return vec4f(0); }
    }
    // Barycentric centre weight, shared by all eight triangles. See coverage.rs.
    let size = vec2f(v.tile.yz);
    let center = size * 0.5 + control.bend;
    let w = min(v.pixel / center, (size - v.pixel) / (size - center));
    let source = v.pixel - control.bend * saturate(min(w.x, w.y));
    return sample_tile(vec4u(v.tile.xyz, v.tile.w & 1u), source) * opacity;
}

@group(0) @binding(2) var canvas: texture_2d<f32>;
@group(0) @binding(3) var scene: texture_2d<f32>;
@group(0) @binding(4) var overlay: texture_2d<f32>;
@group(0) @binding(5) var<uniform> output: vec4u;

@vertex fn full(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
}

// Integrate coverage once across the composed image, as in the single-drawing proof.
fn reduce(p: vec2f) -> vec4f {
    let dim = textureDimensions(canvas);
    if all(dim == output.xy) { return textureLoad(canvas, vec2i(p), 0); }
    let step = vec2f(dim) / vec2f(output.xy);
    let lo = (p - 0.5) * step;
    let hi = (p + 0.5) * step;
    let start = vec2i(floor(lo));
    let end = min(vec2i(dim), vec2i(ceil(hi)));
    var sum = vec4f(0);
    for (var y = start.y; y < end.y; y++) {
        var row = vec4f(0);
        for (var x = start.x; x < end.x; x++) {
            let w = min(hi.x, f32(x+1)) - max(lo.x, f32(x));
            row += textureLoad(canvas, vec2i(x,y), 0) * w;
        }
        sum += row * (min(hi.y, f32(y+1)) - max(lo.y, f32(y)));
    }
    return sum / (step.x * step.y);
}

@fragment fn resolve(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let at = vec2i(pos.xy * vec2f(textureDimensions(scene)) / vec2f(output.xy));
    let bg = premul(textureLoad(scene, at, 0));
    let fg = premul(textureLoad(overlay, at, 0));
    let layers = reduce(pos.xy);
    let c = fg + (layers + bg * (1.0 - layers.a)) * (1.0 - fg.a);
    if c.a < 0.5/255.0 { return vec4f(0); }
    var rgb = linear_to_srgb(saturate(c.rgb / c.a));
    if output.z != 0u { rgb *= c.a; }
    if output.w != 0u { rgb = srgb_to_linear(rgb); }
    return vec4f(rgb, c.a);
}
