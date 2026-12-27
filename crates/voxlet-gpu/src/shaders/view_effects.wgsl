// Screen primitives use normalized top-left coordinates. A ground shadow
// uses world XY axes and the same camera as its caster, even under parallax.
const EFFECT_BOX = 1.0;
const EFFECT_SEGMENT = 2.0;
const EFFECT_SHADOW = 3.0;
struct EffectVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) style: vec4<f32>,
    @location(3) @interpolate(flat) inner: f32,
    @location(4) weighted_depth: vec2<f32>,
}

struct EffectFragment {
    @builtin(frag_depth) depth: f32,
    @location(0) color: vec4<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32,
          @location(0) center_axis: vec4<f32>,
          @location(1) cross_depth: vec4<f32>,
          @location(2) color: vec4<f32>,
          @location(3) style: vec4<f32>) -> EffectVertex {
    var corners = array<vec2<f32>, 6>(
        vec2(-1.,-1.), vec2(1.,-1.), vec2(-1.,1.),
        vec2(-1.,1.), vec2(1.,-1.), vec2(1.,1.)
    );
    let q = corners[i];
    let xy = center_axis.xy + center_axis.zw * q.x + cross_depth.xy * q.y;
    var out: EffectVertex;
    if (style.x == EFFECT_SHADOW) {
        let world = vec3(xy, cross_depth.z);
        out.position = u_cam.view_proj * vec4(world, 1.);
        // Interpolate in world space before the linear depth test. A small
        // receiver bias keeps coplanar fragments stable on a solid floor.
        let depth = select(compute_ortho_depth_raw(world) - 0.000001, style.z, style.z >= 0.);
        out.weighted_depth = vec2(depth, 1.);
    } else {
        let depth = cross_depth.z + select(0., style.z * q.x, style.x == EFFECT_SEGMENT);
        out.position = vec4(xy * vec2(2.,-2.) + vec2(-1.,1.), depth, 1.);
        // Projected line width is constant on screen. Interpolate depth/W
        // and 1/W separately while preserving the screen-space cross-section.
        let weight = select(1., style.w, style.x == EFFECT_SEGMENT && q.x < 0.);
        out.weighted_depth = vec2(depth * weight, weight);
    }
    out.local = q;
    out.color = color;
    out.style = style;
    out.inner = cross_depth.w;
    return out;
}

@fragment
fn fragment(in: EffectVertex) -> EffectFragment {
    let q = in.local;
    let radial = select(length(q), max(abs(q.x), abs(q.y)), in.style.x == EFFECT_BOX);
    let r = select(radial, abs(q.y), in.style.x == EFFECT_SEGMENT);
    if (r > 1. || r < in.inner) { discard; }
    if (in.style.x != EFFECT_SEGMENT && in.style.w < 6.28318) {
        let theta = atan2(q.y, q.x) - in.style.z;
        if (fract(theta / 6.2831853) * 6.2831853 > in.style.w) { discard; }
    }
    var alpha = in.color.a;
    if (in.style.y > 0.) {
        let d = (1. - r) / (1. - in.inner);
        alpha *= pow(max(d, 0.), in.style.y);
    }
    var out: EffectFragment;
    out.color = vec4(in.color.rgb, alpha);
    out.depth = clamp(in.weighted_depth.x / in.weighted_depth.y, 0., 1.);
    return out;
}
