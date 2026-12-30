@group(0) @binding(0) var<storage, read> points: array<vec4f>;

struct Splat {
    @builtin(position) clip: vec4f,
    @location(0) offset: vec2f,
    @location(1) energy: vec3f,
}
@vertex fn splat(@builtin(vertex_index) id: u32, @builtin(instance_index) index: u32) -> Splat {
    let offsets = array<vec2f, 6>(vec2f(-1,-1),vec2f(1,-1),vec2f(-1,1),
                                  vec2f(-1,1),vec2f(1,-1),vec2f(1,1));
    let offset = offsets[id];
    let point = points[2u*index];
    return Splat(vec4f(point.xy + offset*point.zw,0.,1.), offset, points[2u*index+1u].xyz);
}
@fragment fn spread(s: Splat) -> @location(0) vec4f {
    let w = 1. - abs(s.offset);
    return vec4f(s.energy*w.x*w.y,0.);
}
