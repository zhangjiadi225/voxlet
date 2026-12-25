// Pass 3 of 2-Pass EWA 3D Surface Splatting:
// Normalizes linear Gaussian-accumulated albedo, Phong smooth normal, and PBR/anime material
// weights into the standard virtual G-Buffer (`albedo_view`, `normal_ao_view`, `id_mat_view`).
// Pixels with zero EWA weight are discarded so non-surfel geometry (chunks/bricks/cards) is preserved.

@group(0) @binding(0) var t_ewa_albedo: texture_2d<f32>;
@group(0) @binding(1) var t_ewa_normal: texture_2d<f32>;
@group(0) @binding(2) var t_ewa_pbr: texture_2d<f32>;
@group(0) @binding(3) var t_ewa_id: texture_2d<f32>;

struct EwaResolveVsOut {
    @builtin(position) clip_pos: vec4<f32>,
};

struct EwaResolveGbufferOut {
    @location(0) albedo_emissive: vec4<f32>,
    @location(1) normal_ao: vec4<f32>,
    @location(2) id_mat: vec4<f32>,
};

@vertex
fn vs_ewa_fullscreen(@builtin(vertex_index) vid: u32) -> EwaResolveVsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    var out: EwaResolveVsOut;
    out.clip_pos = vec4<f32>(pos[vid], 0.0, 1.0);
    return out;
}

@fragment
fn fs_ewa_resolve(in: EwaResolveVsOut) -> EwaResolveGbufferOut {
    let px = vec2<i32>(in.clip_pos.xy);
    let alb_acc = textureLoad(t_ewa_albedo, px, 0);
    let sum_w = alb_acc.a;
    if (sum_w <= 1e-4) {
        discard;
    }

    let inv_w = 1.0 / sum_w;
    let alb_lin = clamp(alb_acc.rgb * inv_w, vec3<f32>(0.0), vec3<f32>(1.0));
    let alb_srgb = pow(alb_lin, vec3<f32>(1.0 / 2.2));

    let norm_acc = textureLoad(t_ewa_normal, px, 0);
    let n_len = length(norm_acc.xyz);
    let smooth_n = select(vec3<f32>(0.0, 0.0, 1.0), norm_acc.xyz / n_len, n_len > 1e-5);
    let emissive = clamp(norm_acc.w * inv_w, 0.0, 1.0);

    let pbr_acc = textureLoad(t_ewa_pbr, px, 0);
    let metallic = clamp(pbr_acc.x * inv_w, 0.0, 1.0);
    let roughness = clamp(pbr_acc.y * inv_w, 0.04, 1.0);
    let is_unlit = (pbr_acc.z * inv_w) > 0.5;
    let has_outline = (pbr_acc.w * inv_w) > 0.5;

    let mat_kind_u = select(
        select(8u, 9u, has_outline),
        select(10u, 11u, has_outline),
        is_unlit,
    );
    let id_rg = textureLoad(t_ewa_id, px, 0);

    var out: EwaResolveGbufferOut;
    out.albedo_emissive = vec4<f32>(alb_srgb, emissive);
    out.normal_ao = vec4<f32>(smooth_n * 0.5 + 0.5, 0.04 + metallic * 0.96);
    out.id_mat = vec4<f32>(id_rg.x, id_rg.y, f32(mat_kind_u) / 16.0, roughness);
    return out;
}
