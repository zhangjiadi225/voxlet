// Shared footprint for vertex and compute-pretransformed particle paths.
const EWA_SUPPORT_SCALE: f32 = 1.28;

fn ewa_corner_world(
    world_pos: vec3<f32>,
    tan_u: vec3<f32>,
    tan_v: vec3<f32>,
    uv: vec2<f32>,
) -> vec3<f32> {
    let su = tan_u * EWA_SUPPORT_SCALE;
    let sv = tan_v * EWA_SUPPORT_SCALE;
    var corner = world_pos + su * uv.x + sv * uv.y;
    let cam_r = normalize(u_cam.cam_right.xyz);
    let cam_u = normalize(u_cam.cam_up.xyz);
    let min_screen_r = u_cam.cam_forward.w * 0.68;
    let proj_u = vec2<f32>(dot(su, cam_r), dot(su, cam_u));
    let proj_v = vec2<f32>(dot(sv, cam_r), dot(sv, cam_u));
    let len_pu = length(proj_u);
    let len_pv = length(proj_v);
    let proj_area = abs(proj_u.x * proj_v.y - proj_u.y * proj_v.x);
    let proj_major = max(len_pu, len_pv);
    let proj_minor = proj_area / max(proj_major, 1e-5);
    if (proj_minor < min_screen_r) {
        let pad = min_screen_r - proj_minor;
        let u_is_major = len_pu >= len_pv;
        let major_2d = select(proj_v, proj_u, u_is_major);
        let m_len = length(major_2d);
        let minor_2d = select(
            vec2<f32>(0.0, 1.0),
            vec2<f32>(-major_2d.y, major_2d.x) / max(m_len, 1e-5),
            m_len > 1e-5,
        );
        // The shorter projected axis can point to either side of the major
        // axis. Extending it on the wrong side cancels the footprint at
        // grazing angles, leaving stripes even on a fully sampled plane.
        let short_axis = select(proj_u, proj_v, u_is_major);
        let side = select(-1.0, 1.0, dot(minor_2d, short_axis) >= 0.0);
        let minor_world = side * (cam_r * minor_2d.x + cam_u * minor_2d.y);
        let pad_coord = select(uv.x, uv.y, u_is_major);
        corner += minor_world * (pad_coord * pad);
    }
    return corner;
}
