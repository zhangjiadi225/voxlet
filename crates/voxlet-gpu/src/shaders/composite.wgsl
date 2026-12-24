// Pass 2 & 3: Analytic Water Reflections + Cel-Quantized Palette Lighting + 1px Outlines + Upscale Blit

@group(1) @binding(0) var t_albedo: texture_2d<f32>;
@group(1) @binding(1) var t_normal_ao: texture_2d<f32>;
@group(1) @binding(2) var t_id_mat: texture_2d<f32>;
@group(1) @binding(3) var t_depth: texture_depth_2d;

struct FsQuadOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> FsQuadOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0)
    );
    let p = pos[vid];
    var out: FsQuadOut;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn decode_group_id(rg: vec2<f32>) -> i32 {
    let lo = i32(round(rg.x * 255.0));
    let hi = i32(round(rg.y * 255.0));
    return (hi << 8) | lo;
}

fn bayer2x2(px: vec2<i32>) -> f32 {
    let idx = (px.y & 1) * 2 + (px.x & 1);
    if (idx == 0) { return -0.06; }
    if (idx == 1) { return  0.04; }
    if (idx == 2) { return  0.07; }
    return -0.03;
}

fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}

fn reconstruct_world_pos(px: vec2<i32>, raw_depth: f32) -> vec3<f32> {
    let ndc_x = ((f32(px.x) + 0.5) / u_cam.viewport_time.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - ((f32(px.y) + 0.5) / u_cam.viewport_time.y) * 2.0;
    let ro = u_cam.cam_origin.xyz
        + u_cam.cam_right.xyz * (ndc_x * u_cam.cam_right.w)
        + u_cam.cam_up.xyz * (ndc_y * u_cam.cam_up.w);
    return ro + u_cam.cam_forward.xyz * (raw_depth * u_cam.cam_origin.w);
}

fn shade_pixel_lit(albedo: vec3<f32>, emissive: f32, normal: vec3<f32>, ao: f32, world_pos: vec3<f32>, px: vec2<i32>) -> vec3<f32> {
    let night = u_cam.viewport_time.w;
    let sun_dir = normalize(mix(vec3<f32>(-0.48, -0.52, 0.71), vec3<f32>(0.35, -0.45, 0.82), night));
    let ndotl = max(0.0, dot(normal, sun_dir));
    let dither = bayer2x2(px);

    let raw_lit = (0.48 + 0.56 * ndotl) * ao + dither * 0.35;
    var cel = 1.0;
    if (raw_lit < 0.44) {
        cel = 0.56;
    } else if (raw_lit < 0.66) {
        cel = 0.76;
    } else if (raw_lit < 0.88) {
        cel = 0.94;
    } else {
        cel = 1.08;
    }

    let ambient_tint = mix(
        vec3<f32>(1.03, 0.98, 0.90),
        vec3<f32>(0.30, 0.38, 0.62),
        night
    );

    var lit_rgb = albedo * ambient_tint * cel;

    let light_cnt = i32(u_cam.wind_params.w);
    if (night > 0.02 && light_cnt > 0) {
        let lantern_boost = mix(0.22, 1.35, night);
        var lantern_acc = vec3<f32>(0.0);
        for (var li = 0; li < light_cnt; li = li + 1) {
            let l = s_lights[li];
            let to_l = l.pos_radius.xyz - world_pos;
            if (abs(to_l.x) >= l.pos_radius.w || abs(to_l.y) >= l.pos_radius.w) {
                continue;
            }
            let dist = length(to_l);
            if (dist < l.pos_radius.w) {
                let att = clamp(1.0 - dist / l.pos_radius.w, 0.0, 1.0);
                let l_dir = to_l / max(dist, 0.001);
                let facing = 0.35 + 0.65 * max(0.0, dot(normal, l_dir));
                let q_att = floor((att * att * facing + dither * 0.15) * 4.0) / 4.0;
                lantern_acc += l.color_intensity.rgb * (max(0.0, q_att) * l.color_intensity.w * lantern_boost);
            }
        }
        lit_rgb += albedo * lantern_acc + lantern_acc * 0.20;
    }

    if (emissive > 0.02) {
        let glow = mix(0.45, 1.30, night) * emissive;
        lit_rgb = mix(lit_rgb, albedo * (1.15 + glow * 0.45), clamp(emissive * 0.9, 0.0, 1.0));
    }

    return clamp(lit_rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

const PI_F: f32 = 3.14159265;

fn distribution_ggx(ndoth: f32, rough: f32) -> f32 {
    let a = rough * rough;
    let a2 = a * a;
    let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
    return a2 / max(PI_F * denom * denom, 1e-5);
}

fn geometry_schlick_ggx(ndotx: f32, rough: f32) -> f32 {
    let r = rough + 1.0;
    let k = (r * r) * 0.125;
    return ndotx / max(ndotx * (1.0 - k) + k, 1e-5);
}

fn fresnel_schlick(cos_t: f32, f0: vec3<f32>) -> vec3<f32> {
    let m = clamp(1.0 - cos_t, 0.0, 1.0);
    let m2 = m * m;
    return f0 + (vec3<f32>(1.0) - f0) * (m2 * m2 * m);
}

fn fresnel_schlick_rough(cos_t: f32, f0: vec3<f32>, rough: f32) -> vec3<f32> {
    let m = clamp(1.0 - cos_t, 0.0, 1.0);
    let m2 = m * m;
    return f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * (m2 * m2 * m);
}

fn eval_pbr_light(
    n: vec3<f32>,
    v: vec3<f32>,
    l: vec3<f32>,
    radiance: vec3<f32>,
    diffuse_albedo: vec3<f32>,
    f0: vec3<f32>,
    rough: f32,
    clearcoat: f32,
) -> vec3<f32> {
    let ndotl = max(dot(n, l), 0.0);
    if (ndotl <= 0.0) {
        return vec3<f32>(0.0);
    }
    let ndotv = max(dot(n, v), 0.001);
    let h = normalize(v + l);
    let ndoth = max(dot(n, h), 0.0);
    let hdotv = max(dot(h, v), 0.0);

    let ndf = distribution_ggx(ndoth, rough);
    let g = geometry_schlick_ggx(ndotv, rough) * geometry_schlick_ggx(ndotl, rough);
    let f = fresnel_schlick(hdotv, f0);
    let spec = (ndf * g * f) / max(4.0 * ndotv * ndotl, 1e-4);
    let kd = (vec3<f32>(1.0) - f);
    var res = (kd * diffuse_albedo / PI_F + spec) * radiance * ndotl;

    if (clearcoat > 0.01) {
        let cc_ndf = distribution_ggx(ndoth, 0.07);
        let cc_g = geometry_schlick_ggx(ndotv, 0.07) * geometry_schlick_ggx(ndotl, 0.07);
        let cc_f = fresnel_schlick(hdotv, vec3<f32>(0.04));
        let cc_spec = (cc_ndf * cc_g * cc_f) / max(4.0 * ndotv * ndotl, 1e-4);
        res += cc_spec * radiance * ndotl * clearcoat * 0.72;
    }
    return res;
}

fn shade_pbr_studio(
    albedo_srgb: vec3<f32>,
    emissive: f32,
    normal: vec3<f32>,
    metallic: f32,
    roughness: f32,
    world_pos: vec3<f32>,
) -> vec3<f32> {
    let night = u_cam.viewport_time.w;
    let albedo = pow(max(albedo_srgb, vec3<f32>(0.0)), vec3<f32>(2.2));
    let n = normalize(normal);
    let v = normalize(-u_cam.cam_forward.xyz);
    let ndotv = max(dot(n, v), 0.001);
    let rough = clamp(roughness, 0.05, 1.0);
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let diffuse_albedo = albedo * (1.0 - metallic);
    let clearcoat = smoothstep(0.42, 0.14, rough);

    // 3-point studio lighting
    let l_key = normalize(mix(vec3<f32>(-0.50, -0.58, 0.64), vec3<f32>(-0.35, -0.50, 0.79), night));
    let rad_key = mix(vec3<f32>(2.35, 2.28, 2.18), vec3<f32>(0.85, 1.05, 1.45), night);
    let l_fill = normalize(vec3<f32>(0.72, -0.35, 0.58));
    let rad_fill = mix(vec3<f32>(0.68, 0.78, 0.96), vec3<f32>(0.32, 0.48, 0.82), night);
    let l_rim = normalize(vec3<f32>(0.35, 0.78, 0.52));
    let rad_rim = mix(vec3<f32>(1.15, 1.22, 1.40), vec3<f32>(0.95, 1.25, 1.85), night);

    var color = eval_pbr_light(n, v, l_key, rad_key, diffuse_albedo, f0, rough, clearcoat)
        + eval_pbr_light(n, v, l_fill, rad_fill, diffuse_albedo, f0, rough, clearcoat * 0.5)
        + eval_pbr_light(n, v, l_rim, rad_rim, diffuse_albedo, f0, rough, clearcoat);

    // Scene point lights (showroom bollards)
    let light_cnt = i32(u_cam.wind_params.w);
    if (light_cnt > 0) {
        let p_boost = mix(0.35, 1.45, night);
        for (var li = 0; li < light_cnt; li = li + 1) {
            let lgt = s_lights[li];
            let to_l = lgt.pos_radius.xyz - world_pos;
            let dist = length(to_l);
            if (dist < lgt.pos_radius.w && dist > 1e-3) {
                let att = clamp(1.0 - dist / lgt.pos_radius.w, 0.0, 1.0);
                let l_rad = lgt.color_intensity.rgb * (att * att * lgt.color_intensity.w * p_boost);
                color += eval_pbr_light(n, v, to_l / dist, l_rad, diffuse_albedo, f0, rough, clearcoat);
            }
        }
    }

    // Procedural studio hemisphere diffuse IBL
    let sky_col = mix(vec3<f32>(0.76, 0.84, 0.98), vec3<f32>(0.18, 0.28, 0.52), night);
    let ground_col = mix(vec3<f32>(0.24, 0.26, 0.32), vec3<f32>(0.06, 0.08, 0.14), night);
    color += mix(ground_col, sky_col, n.z * 0.5 + 0.5) * diffuse_albedo * mix(0.68, 0.30, night);

    // Procedural studio softbox specular IBL
    let r = reflect(-v, n);
    let horizon = exp(-abs(r.z) * 5.0);
    let overhead = smoothstep(0.32, 0.68, r.z);
    let strip_x = smoothstep(0.62, 0.22, abs(r.x));
    let softbox = select(0.0, 1.0, r.z > 0.62) * strip_x * 1.4;
    let ibl_sky = mix(vec3<f32>(0.82, 0.90, 1.04), vec3<f32>(0.26, 0.42, 0.78), night);
    let ibl_hor = mix(vec3<f32>(0.42, 0.48, 0.60), vec3<f32>(0.14, 0.22, 0.42), night);
    let env_rad = ibl_hor * horizon * 0.7 + ibl_sky * (overhead * 0.85 + softbox) + ground_col * max(-r.z, 0.0) * 0.45;
    let fres_env = fresnel_schlick_rough(ndotv, f0, rough);
    color += env_rad * fres_env * (1.0 - rough * 0.78);
    if (clearcoat > 0.01) {
        let cc_fres = fresnel_schlick_rough(ndotv, vec3<f32>(0.04), 0.08);
        color += env_rad * cc_fres * clearcoat * 0.85;
    }

    // Grazing Fresnel rim sheen for crisp AAA silhouette separation
    let rim_pow = pow(1.0 - ndotv, 4.0);
    color += mix(vec3<f32>(0.48, 0.62, 0.86), vec3<f32>(0.36, 0.62, 1.0), night) * rim_pow * mix(0.22, 0.42, night);

    // Emissive HDR glow (headlights, taillights, neon strips)
    color += albedo * emissive * mix(1.8, 3.4, night);

    // ACES filmic tone mapping + sRGB encode
    let mapped = (color * (2.51 * color + 0.03)) / (color * (2.43 * color + 0.59) + 0.14);
    return pow(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

@fragment
fn fs_composite(in: FsQuadOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(i32(u_cam.viewport_time.x), i32(u_cam.viewport_time.y));
    let px = clamp(vec2<i32>(in.clip_pos.xy), vec2<i32>(0), dims - vec2<i32>(1));
    let night = u_cam.viewport_time.w;

    let raw_depth = textureLoad(t_depth, px, 0);
    let alb = textureLoad(t_albedo, px, 0);
    let nao = textureLoad(t_normal_ao, px, 0);
    let idm = textureLoad(t_id_mat, px, 0);

    let silk_base = mix(u_cam.silk_day.rgb, u_cam.silk_night.rgb, night);
    var final_rgb = silk_base;

    let has_geo = raw_depth < 0.9995 && nao.a > 0.01;
    var effective_depth = raw_depth;
    var center_group = select(0, decode_group_id(idm.xy), has_geo);
    var center_normal = normalize(nao.xyz * 2.0 - 1.0);

    var center_mat_kind = 0;
    if (has_geo) {
        let wpos = reconstruct_world_pos(px, raw_depth);
        center_mat_kind = i32(round(idm.z * 16.0));
        if (center_mat_kind == 7) {
            // Preserve lossless illustration / anime RGB colors in daylight without muddy cel banding.
            final_rgb = mix(alb.rgb, alb.rgb * vec3<f32>(0.42, 0.48, 0.72), night);
            let light_cnt = i32(u_cam.wind_params.w);
            if (night > 0.02 && light_cnt > 0) {
                var lantern_acc = vec3<f32>(0.0);
                for (var li = 0; li < light_cnt; li = li + 1) {
                    let l = s_lights[li];
                    let to_l = l.pos_radius.xyz - wpos;
                    if (abs(to_l.x) >= l.pos_radius.w || abs(to_l.y) >= l.pos_radius.w) {
                        continue;
                    }
                    let dist = length(to_l);
                    if (dist < l.pos_radius.w) {
                        let att = clamp(1.0 - dist / l.pos_radius.w, 0.0, 1.0);
                        lantern_acc += l.color_intensity.rgb * (att * att * l.color_intensity.w * night * 0.95);
                    }
                }
                final_rgb = clamp(final_rgb + alb.rgb * lantern_acc, vec3<f32>(0.0), vec3<f32>(1.0));
            }
        } else if (center_mat_kind == 8) {
            let metallic = clamp((nao.a - 0.04) / 0.96, 0.0, 1.0);
            final_rgb = shade_pbr_studio(alb.rgb, alb.a, center_normal, metallic, idm.w, wpos);
        } else {
            final_rgb = shade_pixel_lit(alb.rgb, alb.a, center_normal, nao.a, wpos, px);
        }
    }

    if (u_cam.water_params.w > 0.5 && abs(u_cam.cam_forward.z) > 1e-4) {
        let ndc_x = ((f32(px.x) + 0.5) / u_cam.viewport_time.x) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((f32(px.y) + 0.5) / u_cam.viewport_time.y) * 2.0;
        let ro = u_cam.cam_origin.xyz
            + u_cam.cam_right.xyz * (ndc_x * u_cam.cam_right.w)
            + u_cam.cam_up.xyz * (ndc_y * u_cam.cam_up.w);
        let t_water = (u_cam.water_params.x - ro.z) / u_cam.cam_forward.z;
        let water_depth_norm = t_water / u_cam.cam_origin.w;

        if (water_depth_norm > 0.0001 && water_depth_norm < raw_depth) {
            let wp = ro + u_cam.cam_forward.xyz * t_water;
            if (wp.x >= u_cam.water_bounds.x && wp.x <= u_cam.water_bounds.y &&
                wp.y >= u_cam.water_bounds.z && wp.y <= u_cam.water_bounds.w) {

                let submerged_dz = select(
                    8.0,
                    (raw_depth - water_depth_norm) * u_cam.cam_origin.w * abs(u_cam.cam_forward.z),
                    has_geo
                );

                let tick_t = floor(u_cam.viewport_time.z * 10.0) / 10.0;
                let flow_uv = floor((wp.xy - u_cam.water_params.yz * tick_t * 5.5) * 0.85);
                let wave1 = sin(flow_uv.x * 0.45 + flow_uv.y * 0.95 + tick_t * 2.6);
                let wave2 = cos(flow_uv.x * 0.85 - flow_uv.y * 0.55 - tick_t * 1.9);
                let ripple = wave1 * 0.55 + wave2 * 0.45;

                let shallow_t = clamp(1.0 - submerged_dz / 5.5, 0.0, 1.0);
                var water_col = mix(u_cam.water_deep.rgb, u_cam.water_shallow.rgb, shallow_t);
                water_col *= mix(vec3<f32>(1.0), vec3<f32>(0.24, 0.32, 0.52), night);

                if (has_geo && submerged_dz < 4.5) {
                    water_col = mix(final_rgb * 0.72, water_col, clamp(0.48 + submerged_dz * 0.12, 0.45, 0.92));
                }

                let wpp = u_cam.cam_forward.w;
                let cos_pitch = max(0.25, u_cam.cam_up.z);
                var refl_rgb = vec3<f32>(0.0);
                var refl_hit = 0.0;
                let ripple_shift = i32(round(ripple * 1.6));
                for (var step_i = 1; step_i <= 18; step_i = step_i + 1) {
                    let dy_px = step_i * 3;
                    let r_px = vec2<i32>(clamp(px.x + ripple_shift, 0, dims.x - 1), px.y - dy_px);
                    if (r_px.y < 0) { break; }
                    let r_d = textureLoad(t_depth, r_px, 0);
                    if (r_d < 0.999) {
                        let r_wpos = reconstruct_world_pos(r_px, r_d);
                        let h_above = r_wpos.z - u_cam.water_params.x;
                        let expected_dy = i32(round((2.0 * h_above * cos_pitch) / max(wpp, 0.01)));
                        if (h_above > 0.6 && abs(expected_dy - dy_px) <= 6) {
                            let r_alb = textureLoad(t_albedo, r_px, 0);
                            let r_nao = textureLoad(t_normal_ao, r_px, 0);
                            let r_norm = normalize(r_nao.xyz * 2.0 - 1.0);
                            refl_rgb = shade_pixel_lit(r_alb.rgb, r_alb.a, r_norm, r_nao.a, r_wpos, r_px);
                            refl_hit = clamp(1.0 - f32(dy_px) / 62.0, 0.18, 0.85);
                            if (r_alb.a > 0.2) {
                                refl_hit = min(0.95, refl_hit + night * 0.45);
                            }
                            break;
                        }
                    }
                }
                if (refl_hit > 0.01) {
                    water_col = mix(water_col, refl_rgb * 0.88, refl_hit * 0.46);
                }

                if (submerged_dz < (1.25 + ripple * 0.35)) {
                    let foam_col = mix(u_cam.water_foam.rgb, u_cam.water_foam.rgb * vec3<f32>(0.45, 0.55, 0.78), night);
                    water_col = mix(water_col, foam_col, 0.78);
                } else if (ripple > 0.68) {
                    water_col += mix(vec3<f32>(0.10, 0.11, 0.09), vec3<f32>(0.05, 0.08, 0.14), night);
                }

                final_rgb = clamp(water_col, vec3<f32>(0.0), vec3<f32>(1.0));
                effective_depth = water_depth_norm;
                center_group = 0;
                center_normal = vec3<f32>(0.0, 0.0, 1.0);
            }
        }
    }

    if (center_group > 1 && center_mat_kind != 7 && center_mat_kind != 8) {
        let offsets = array<vec2<i32>, 4>(
            vec2<i32>(-1, 0),
            vec2<i32>( 1, 0),
            vec2<i32>( 0, -1),
            vec2<i32>( 0,  1)
        );
        var is_silhouette = false;
        var is_self_occ = false;
        var is_crease = false;
        let self_occ_thresh = max(9.5, u_cam.cam_forward.w * 6.0) / u_cam.cam_origin.w;
        let crease_thresh = max(2.8, u_cam.cam_forward.w * 2.5) / u_cam.cam_origin.w;
        let group_eps = 0.35 / u_cam.cam_origin.w;

        for (var oi = 0; oi < 4; oi = oi + 1) {
            let npx = clamp(px + offsets[oi], vec2<i32>(0), dims - vec2<i32>(1));
            let nd = textureLoad(t_depth, npx, 0);
            let nidm = textureLoad(t_id_mat, npx, 0);
            let nnao = textureLoad(t_normal_ao, npx, 0);
            let n_has = nd < 0.9995 && nnao.a > 0.01;
            let n_grp = select(0, decode_group_id(nidm.xy), n_has);

            if (n_grp != center_group && effective_depth < nd - group_eps) {
                is_silhouette = true;
                break;
            }
            if (n_grp == center_group && effective_depth < nd - self_occ_thresh) {
                is_self_occ = true;
            }
            if (n_grp == center_group && abs(effective_depth - nd) < crease_thresh * 0.5) {
                let n_norm = normalize(nnao.xyz * 2.0 - 1.0);
                if (dot(center_normal, n_norm) < 0.45 && center_normal.z > n_norm.z + 0.2) {
                    is_crease = true;
                }
            }
        }

        if (is_silhouette) {
            let ink_outline = mix(
                vec3<f32>(0.13, 0.10, 0.09),
                vec3<f32>(0.04, 0.05, 0.10),
                night
            );
            final_rgb = mix(final_rgb, ink_outline, 0.86);
        } else if (is_self_occ) {
            final_rgb = final_rgb * 0.78;
        } else if (is_crease) {
            final_rgb = clamp(final_rgb * 1.06, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }

    return vec4<f32>(final_rgb, 1.0);
}

@group(0) @binding(0) var t_lowres: texture_2d<f32>;
@group(0) @binding(1) var s_nearest: sampler;

@fragment
fn fs_blit(in: FsQuadOut) -> @location(0) vec4<f32> {
    return textureSample(t_lowres, s_nearest, in.uv);
}
