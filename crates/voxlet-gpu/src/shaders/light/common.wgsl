// Shared by analytic emitter generation and photographic response.
struct Emitter {
    // Exclusive end in the packed point buffer, family, count, samples.
    range: vec4u,
    seed: u32,
    gain: f32,
    padding: vec2u,
    controls: vec4f,
    stops: array<vec4f, 6>,
}
struct Flare {
    center: vec2f,
    rays: u32,
    extent: f32,
    color: vec4f,
    glow: vec4f,
    profiles: array<vec4f, 6>,
}
struct Frame {
    view: vec2f,
    center: vec2f,
    radius: f32,
    angle: f32,
    tilt: f32,
    stretch: f32,
    time: f32,
    flatten: f32,
    collapse: f32,
    height: f32,
    anchor_offset: u32,
    point_count: u32,
    diffusion_count: u32,
    flare_count: u32,
    response: f32,
    intensity: f32,
    power: f32,
    padding: f32,
    diffusion: array<vec4f, 6>,
    sky: array<vec4f, 9>,
    flares: array<Flare, 4>,
    emitters: array<Emitter, 8>,
}
@group(0) @binding(2) var<uniform> frame: Frame;

const tau = 6.28318530718;
fn heading(a: f32) -> vec2f { return vec2f(cos(a),sin(a)); }
fn rotate(p: vec2f, a: f32) -> vec2f {
    let dir = heading(a);
    return dir*p.x + vec2f(-dir.y,dir.x)*p.y;
}
fn bell(x: f32) -> f32 { return exp(-x*x); }
