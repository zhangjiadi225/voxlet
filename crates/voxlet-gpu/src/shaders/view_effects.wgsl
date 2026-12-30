// Screen primitives use normalized top-left coordinates. A ground shadow
// uses world XY axes and the same camera as its caster, even under parallax.
const EFFECT_BOX = 1.0;
const EFFECT_SEGMENT = 2.0;
const EFFECT_SHADOW = 3.0;
const EFFECT_GLOW = 4.0;
const EFFECT_GLINT = 5.0;
const EFFECT_CONE = 6.0;
const EFFECT_STAR = 7.0;
const EFFECT_RING = 8.0;
const SCREEN_TAG = 16.0;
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
    var q = corners[i];
    // Include the boundary pixels of a hairline even if neither centre hits
    // the line. The fragment then integrates its actual subpixel coverage.
    if (style.x >= SCREEN_TAG) {
        let axes = vec2f(length(center_axis.zw * u_cam.viewport_time.xy),
                         length(cross_depth.xy * u_cam.viewport_time.xy));
        q *= 1. + .5 / max(axes, vec2f(0.00001));
    }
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
    let screen = in.style.x >= SCREEN_TAG;
    let code = u32(in.style.x);
    let kind = f32(code & 15u);
    let pixel = max(fwidth(q), vec2f(.00001));
    let radius = length(q);
    let dr = max(fwidth(radius), .00001);
    let radial = select(radius, max(abs(q.x), abs(q.y)), kind == EFFECT_BOX);
    let r = select(radial, abs(q.y), kind == EFFECT_SEGMENT);
    // Derivatives must run in uniform control flow, even when the primitive
    // kind is flat across one triangle. Adjacent primitives can differ.
    let star = max(abs(q.x),abs(q.y)) + 3.04061 * min(abs(q.x),abs(q.y));
    let starWidth = max(fwidth(star), .00001);
    let inner = 1. - 2. * vec2f(in.inner, in.style.y);
    let hole = length(q / max(vec2f(.00001), inner));
    let holeWidth = max(fwidth(hole), .00001);
    var alpha = in.color.a;
    var rgb = in.color.rgb;
    if (code >= 32u) {
        let widths = vec3f(vec3u(code >> 5u, code >> 11u, code >> 17u) & vec3u(63u)) * .01;
        let uv = in.position.xy / u_cam.viewport_time.xy;
        let edge = saturate(vec3f(min(uv.x, 1.-uv.x), uv.y, 1.-uv.y) / max(widths,vec3f(.00001)));
        alpha *= edge.x * edge.y * edge.z;
    }
    if (kind == EFFECT_STAR) {
        alpha *= saturate((1.-star) / starWidth + .5);
    } else if (kind == EFFECT_RING) {
        // Normalize the two inner radii independently. The outer radii
        // already include half a stroke. Tiny ripples have no interior.
        let coverage = saturate((1.-hole) / holeWidth + .5);
        alpha *= max(0., saturate((1.-r) / dr + .5) - select(0., coverage, all(inner > vec2f(0.))));
    } else if (kind == EFFECT_GLOW) {
        rgb = mix(vec3f(1.), rgb, min(1., r / .09));
        alpha *= mix(1., .396, saturate((r - .09) / .26)) * saturate((1. - r) / .65);
    } else if (kind == EFFECT_GLINT) {
        let x = abs(q.x);
        let u = 1. - sqrt(min(1., x));
        let arc = u * u + .089 * (1. - u) * u;
        rgb = mix(vec3f(1.), rgb, saturate((x - .04) / .24));
        alpha *= saturate((1. - x) / .72) * saturate((arc - abs(q.y)) / pixel.y + .5);
    } else if (kind == EFFECT_CONE) {
        let u = saturate(.5 + .5 * q.x);
        alpha *= (1. - u) * saturate((u - abs(q.y)) / pixel.y + .5);
    } else if (screen && kind == EFFECT_BOX) {
        let edges = saturate((1. - abs(q)) / pixel + .5) - saturate((-1. - abs(q)) / pixel + .5);
        alpha *= edges.x * edges.y;
    } else if (screen) {
        let edge = saturate((1. - r) / dr + .5);
        alpha *= edge - select(0., saturate((in.inner - r) / dr + .5), in.inner > 0.);
    } else if (r > 1. || r < in.inner) { discard; }
    if (kind != EFFECT_SEGMENT && in.style.w < 6.28318) {
        let theta = atan2(q.y, q.x) - in.style.z;
        if (fract(theta / 6.2831853) * 6.2831853 > in.style.w) { discard; }
    }
    if (in.style.y > 0. && kind != EFFECT_RING) {
        let d = max(0., 1. - r) / (1. - in.inner);
        alpha *= pow(max(d, 0.), in.style.y);
    }
    var out: EffectFragment;
    out.color = vec4(select(rgb, rgb * alpha, screen), alpha);
    out.depth = clamp(in.weighted_depth.x / in.weighted_depth.y, 0., 1.);
    return out;
}
