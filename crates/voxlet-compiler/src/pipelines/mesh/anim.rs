use std::collections::{HashMap, HashSet};

use glam::{Mat4, Quat, Vec2, Vec3};
use image::RgbaImage;
use voxlet_format::{
    BoneKeyframe, BoneTrack, BoneVisual, EasingKind, LoopMode, MotionClip3D, RigBoneSpec,
    RigTemplate, SparseSurfaceVolume, VoxelBrickAsset, VoxelBrickFrame, SURFACE_BLOCK_WORDS,
    SURFACE_EMPTY_CELL,
};

use super::types::{
    linear_to_srgb, sample_tex_rgba, srgb_to_linear, AlphaMode, AnimImportReport, BakeMeshReport,
    BakedTriangle, GlbAnimChannel, GlbAnimInterpolation, GlbAnimProperty, GlbAnimationClip,
    GlbJointSpec, LoadedAnimatedGlb, SkinnedBakedTriangle, VoxelAccum,
};

struct RasterizeParams<'a> {
    tris: &'a [BakedTriangle],
    textures: &'a [RgbaImage],
    bmin: Vec3,
    dims: [u16; 3],
    scale: f32,
    frame_name: &'a str,
}

fn rasterize_sparse_frame(params: &RasterizeParams<'_>) -> (VoxelBrickFrame, usize, usize, usize) {
    let [dims_x, dims_y, dims_z] = params.dims;
    let mut accum: HashMap<(u16, u16, u16), VoxelAccum> = HashMap::new();

    for tri in params.tris {
        let p0 = (tri.pos[0] - params.bmin) * params.scale + Vec3::splat(1.0);
        let p1 = (tri.pos[1] - params.bmin) * params.scale + Vec3::splat(1.0);
        let p2 = (tri.pos[2] - params.bmin) * params.scale + Vec3::splat(1.0);
        let max_edge = p1.distance(p0).max(p2.distance(p0)).max(p2.distance(p1));
        let steps = (max_edge / 0.35).ceil().clamp(1.0, 512.0) as i32;
        let tex = tri.texture_idx.and_then(|ti| params.textures.get(ti));
        let mr_tex = tri.mr_texture_idx.and_then(|ti| params.textures.get(ti));
        let em_tex = tri
            .emissive_texture_idx
            .and_then(|ti| params.textures.get(ti));

        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let rem = steps - i;
            for j in 0..=rem {
                let v = j as f32 / steps as f32;
                let w = 1.0 - u - v;
                let p = p0 * w + p1 * u + p2 * v;
                let n = (tri.norm[0] * w + tri.norm[1] * u + tri.norm[2] * v).normalize_or(Vec3::Z);
                let uv = tri.uv[0] * w + tri.uv[1] * u + tri.uv[2] * v;
                let v_gltf = 1.0 - uv.y;
                let uv_t = Vec2::new(
                    uv.x * tri.uv_scale.x + tri.uv_offset.x,
                    1.0 - (v_gltf * tri.uv_scale.y + tri.uv_offset.y),
                );

                let (mut base_lin, eff_alpha) = if let Some(t) = tex {
                    let tc = sample_tex_rgba(t, uv_t);
                    (
                        [
                            srgb_to_linear(tc[0]) * tri.base_color[0],
                            srgb_to_linear(tc[1]) * tri.base_color[1],
                            srgb_to_linear(tc[2]) * tri.base_color[2],
                        ],
                        tc[3] * tri.base_color[3],
                    )
                } else {
                    (
                        [tri.base_color[0], tri.base_color[1], tri.base_color[2]],
                        tri.base_color[3],
                    )
                };

                if !tri.is_glass
                    && ((tri.alpha_mode == AlphaMode::Mask && eff_alpha < tri.alpha_cutoff)
                        || (tri.alpha_mode == AlphaMode::Blend && eff_alpha < 0.25))
                {
                    continue;
                }

                let (roughness, metallic) = if tri.is_glass {
                    base_lin = [0.015, 0.035, 0.065];
                    (0.05f32, 0.28f32)
                } else if let Some(mt) = mr_tex {
                    let mc = sample_tex_rgba(mt, uv_t);
                    (
                        (mc[1] * tri.roughness_factor).clamp(0.04, 1.0),
                        (mc[2] * tri.metallic_factor).clamp(0.0, 1.0),
                    )
                } else {
                    (
                        tri.roughness_factor.clamp(0.04, 1.0),
                        tri.metallic_factor.clamp(0.0, 1.0),
                    )
                };

                let em_lin = if let Some(et) = em_tex {
                    let ec = sample_tex_rgba(et, uv_t);
                    [
                        srgb_to_linear(ec[0]) * tri.emissive_factor[0],
                        srgb_to_linear(ec[1]) * tri.emissive_factor[1],
                        srgb_to_linear(ec[2]) * tri.emissive_factor[2],
                    ]
                } else {
                    tri.emissive_factor
                };
                let em_mag = em_lin[0].max(em_lin[1]).max(em_lin[2]);
                let emissive_val = if em_mag > 0.04 {
                    base_lin = [
                        base_lin[0].max(em_lin[0]).min(1.0),
                        base_lin[1].max(em_lin[1]).min(1.0),
                        base_lin[2].max(em_lin[2]).min(1.0),
                    ];
                    (em_mag / 1.5).clamp(0.0, 1.0)
                } else {
                    0.0
                };

                let vx = (p.x.floor() as i32).clamp(0, dims_x as i32 - 1) as u16;
                let vy = (p.y.floor() as i32).clamp(0, dims_y as i32 - 1) as u16;
                let vz = (p.z.floor() as i32).clamp(0, dims_z as i32 - 1) as u16;
                let entry = accum.entry((vx, vy, vz)).or_default();
                entry.r += base_lin[0];
                entry.g += base_lin[1];
                entry.b += base_lin[2];
                entry.nx += n.x;
                entry.ny += n.y;
                entry.nz += n.z;
                entry.rough += roughness;
                entry.metallic += metallic;
                entry.emissive += emissive_val;
                entry.count += 1.0;
            }
        }
    }

    let gx = dims_x.div_ceil(8);
    let gy = dims_y.div_ceil(8);
    let gz = dims_z.div_ceil(8);
    let total_blocks = (gx as usize) * (gy as usize) * (gz as usize);
    let mut macro_cells = vec![SURFACE_EMPTY_CELL; total_blocks];
    let mut blocks: Vec<Vec<u32>> = Vec::new();
    let active_voxels = accum.len();

    let mut ao_offsets = Vec::with_capacity(18);
    for dz in -1i32..=1 {
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let man = dx.abs() + dy.abs() + dz.abs();
                if (1..=2).contains(&man) {
                    ao_offsets.push((
                        dx,
                        dy,
                        dz,
                        Vec3::new(dx as f32, dy as f32, dz as f32).normalize(),
                    ));
                }
            }
        }
    }

    for (&(vx, vy, vz), a) in &accum {
        let mx = (vx / 8) as usize;
        let my = (vy / 8) as usize;
        let mz = (vz / 8) as usize;
        let m_idx = (mz * (gy as usize) + my) * (gx as usize) + mx;
        let blk_id = if macro_cells[m_idx] == SURFACE_EMPTY_CELL {
            let id = blocks.len() as u32;
            macro_cells[m_idx] = id;
            blocks.push(vec![0u32; SURFACE_BLOCK_WORDS]);
            id
        } else {
            macro_cells[m_idx]
        };

        let lx = (vx % 8) as usize;
        let ly = (vy % 8) as usize;
        let lz = (vz % 8) as usize;
        let w_off = ((lz * 8 + ly) * 8 + lx) * 2;

        let inv_c = 1.0 / a.count.max(1.0);
        let unit_n = Vec3::new(a.nx, a.ny, a.nz).normalize_or(Vec3::Z);
        let metallic = (a.metallic * inv_c).clamp(0.0, 1.0);
        let rough = (a.rough * inv_c).clamp(0.04, 1.0);
        let emissive = (a.emissive * inv_c).clamp(0.0, 1.0);

        let mut occ_weight = 0.0f32;
        for &(dx, dy, dz, dir) in &ao_offsets {
            let w = dir.dot(unit_n) - 0.35;
            if w <= 0.0 {
                continue;
            }
            let nx = vx as i32 + dx;
            let ny = vy as i32 + dy;
            let nz = vz as i32 + dz;
            if nx >= 0
                && ny >= 0
                && nz >= 0
                && accum.contains_key(&(nx as u16, ny as u16, nz as u16))
            {
                occ_weight += w;
            }
        }
        let cavity_ao = (1.0 - (occ_weight / 2.2).min(1.0) * 0.45).clamp(0.55, 1.0);
        let ao_mul = 1.0 - (1.0 - cavity_ao) * (1.0 - emissive);

        let r = (linear_to_srgb(a.r * inv_c * ao_mul) * 255.0).round() as u8;
        let g = (linear_to_srgb(a.g * inv_c * ao_mul) * 255.0).round() as u8;
        let b = (linear_to_srgb(a.b * inv_c * ao_mul) * 255.0).round() as u8;
        let meta_a = (255.0 - metallic * 254.0).round().clamp(1.0, 255.0) as u8;
        let rgba_u32 = u32::from_le_bytes([r, g, b, meta_a]);

        let oct = voxlet_format::encode_octahedral_normal([unit_n.x, unit_n.y, unit_n.z]);
        let rough_u8 = (rough * 255.0).round() as u8;
        let emissive_u8 = (emissive * 255.0).round() as u8;
        let norm_u32 = u32::from_le_bytes([oct[0], oct[1], rough_u8, emissive_u8]);

        blocks[blk_id as usize][w_off] = rgba_u32;
        blocks[blk_id as usize][w_off + 1] = norm_u32;
    }

    let occupied_blocks = blocks.len();
    let sparse = SparseSurfaceVolume {
        grid_dims: [gx, gy, gz],
        macro_cells,
        blocks,
    };
    let frame = VoxelBrickFrame {
        name: params.frame_name.into(),
        voxels: Vec::new(),
        sparse_surface: Some(sparse),
    };
    (frame, occupied_blocks, total_blocks, active_voxels)
}

pub(crate) fn compute_joint_world_mats(
    joints: &[GlbJointSpec],
    locals: &[(Vec3, Quat, Vec3)],
) -> Vec<Mat4> {
    let mut worlds = Vec::with_capacity(joints.len());
    for (ji, j) in joints.iter().enumerate() {
        let (t, r, s) = locals[ji];
        let local_m = Mat4::from_scale_rotation_translation(s, r.normalize(), t);
        let wm = match j.parent_joint_idx {
            Some(pi) if pi < ji => worlds[pi] * local_m,
            _ => local_m,
        };
        worlds.push(wm);
    }
    worlds
}

fn skin_triangles(skinned_tris: &[SkinnedBakedTriangle], skin_mats: &[Mat4]) -> Vec<BakedTriangle> {
    let mut out = Vec::with_capacity(skinned_tris.len());
    for st in skinned_tris {
        let tri = &st.tri;
        let mut wp = [Vec3::ZERO; 3];
        let mut wn = [Vec3::ZERO; 3];
        for k in 0..3 {
            let w = st.weights[k];
            let wsum = w[0] + w[1] + w[2] + w[3];
            if wsum <= 1e-5 {
                wp[k] = tri.pos[k];
                wn[k] = tri.norm[k];
            } else {
                let inv_s = 1.0 / wsum;
                let mut p_acc = Vec3::ZERO;
                let mut n_acc = Vec3::ZERO;
                for j in 0..4 {
                    if w[j] <= 1e-5 {
                        continue;
                    }
                    let sm = skin_mats
                        .get(st.joints[k][j] as usize)
                        .copied()
                        .unwrap_or(Mat4::IDENTITY);
                    let wf = w[j] * inv_s;
                    p_acc += sm.transform_point3(tri.pos[k]) * wf;
                    n_acc += sm.transform_vector3(tri.norm[k]) * wf;
                }
                wp[k] = p_acc;
                wn[k] = n_acc;
            }
        }
        let face_n = (wp[1] - wp[0]).cross(wp[2] - wp[0]).normalize_or(Vec3::Z);
        out.push(BakedTriangle {
            pos: wp,
            norm: [
                wn[0].normalize_or(face_n),
                wn[1].normalize_or(face_n),
                wn[2].normalize_or(face_n),
            ],
            ..tri.clone()
        });
    }
    out
}

fn sample_channel_value(ch: &GlbAnimChannel, t_sec: f32) -> [f32; 4] {
    if ch.values.is_empty() || ch.times.is_empty() {
        return match ch.property {
            GlbAnimProperty::Rotation => [0.0, 0.0, 0.0, 1.0],
            GlbAnimProperty::Scale => [1.0, 1.0, 1.0, 0.0],
            GlbAnimProperty::Translation => [0.0, 0.0, 0.0, 0.0],
        };
    }
    if ch.times.len() == 1 || t_sec <= ch.times[0] {
        return ch.values[0];
    }
    let last_i = ch.times.len() - 1;
    if t_sec >= ch.times[last_i] {
        return ch.values[last_i];
    }

    // glTF STEP is right-continuous, including interior keys.
    let idx = ch.times.partition_point(|&t| t <= t_sec) - 1;
    if ch.interpolation == GlbAnimInterpolation::Step {
        return ch.values[idx];
    }
    let t0 = ch.times[idx];
    let t1 = ch.times[idx + 1];
    let u = ((t_sec - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0);
    let v0 = ch.values[idx];
    let v1 = ch.values[idx + 1];
    match ch.property {
        GlbAnimProperty::Rotation => {
            let q0 = Quat::from_array(v0).normalize();
            let mut q1 = Quat::from_array(v1).normalize();
            if q0.dot(q1) < 0.0 {
                q1 = -q1;
            }
            q0.slerp(q1, u).normalize().to_array()
        }
        GlbAnimProperty::Translation | GlbAnimProperty::Scale => [
            v0[0] + (v1[0] - v0[0]) * u,
            v0[1] + (v1[1] - v0[1]) * u,
            v0[2] + (v1[2] - v0[2]) * u,
            0.0,
        ],
    }
}

pub(crate) fn sample_joint_locals(
    joints: &[GlbJointSpec],
    clip: &GlbAnimationClip,
    t_sec: f32,
) -> Vec<(Vec3, Quat, Vec3)> {
    let mut locals: Vec<(Vec3, Quat, Vec3)> = joints
        .iter()
        .map(|j| {
            (
                Vec3::from_array(j.rest_translation),
                Quat::from_array(j.rest_rotation).normalize(),
                Vec3::from_array(j.rest_scale),
            )
        })
        .collect();
    let node_to_joint: HashMap<usize, usize> = joints
        .iter()
        .enumerate()
        .map(|(ji, j)| (j.node_idx, ji))
        .collect();
    for ch in &clip.channels {
        let Some(&ji) = node_to_joint.get(&ch.joint_node_idx) else {
            continue;
        };
        let v = sample_channel_value(ch, t_sec);
        match ch.property {
            GlbAnimProperty::Translation => locals[ji].0 = Vec3::new(v[0], v[1], v[2]),
            GlbAnimProperty::Rotation => locals[ji].1 = Quat::from_array(v).normalize(),
            GlbAnimProperty::Scale => locals[ji].2 = Vec3::new(v[0], v[1], v[2]),
        }
    }
    locals
}

fn tri_dominant_joint(st: &SkinnedBakedTriangle, joint_count: usize) -> usize {
    if joint_count == 0 {
        return 0;
    }
    let mut scores: Vec<(usize, f32)> = Vec::new();
    for k in 0..3 {
        for slot in 0..4 {
            let w = st.weights[k][slot];
            if w <= 1e-5 {
                continue;
            }
            let ji = (st.joints[k][slot] as usize).min(joint_count - 1);
            if let Some(entry) = scores.iter_mut().find(|e| e.0 == ji) {
                entry.1 += w;
            } else {
                scores.push((ji, w));
            }
        }
    }
    scores
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|e| e.0)
        .unwrap_or(0)
}

fn safe_scale_ratio(anim: f32, rest: f32) -> f32 {
    if rest.abs() > 1e-5 {
        anim / rest
    } else {
        1.0
    }
}

pub(crate) fn bbox_of_tris(tris: &[BakedTriangle]) -> (Vec3, Vec3) {
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for tri in tris {
        for p in tri.pos {
            bmin = bmin.min(p);
            bmax = bmax.max(p);
        }
    }
    if !bmin.x.is_finite() {
        (Vec3::ZERO, Vec3::ONE)
    } else {
        (bmin, bmax)
    }
}

fn unique_bone_ids(joints: &[GlbJointSpec]) -> Vec<String> {
    let mut used = HashSet::new();
    let mut out = Vec::with_capacity(joints.len());
    for (ji, j) in joints.iter().enumerate() {
        let base = if j.name.is_empty() {
            format!("joint_{ji}")
        } else {
            j.name.clone()
        };
        if used.insert(base.clone()) {
            out.push(base);
        } else {
            let mut suffix = 1usize;
            loop {
                let candidate = format!("{base}_{suffix}");
                if used.insert(candidate.clone()) {
                    out.push(candidate);
                    break;
                }
                suffix += 1;
            }
        }
    }
    out
}

pub(crate) fn sanitize_clip_id(name: &str, idx: usize) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        format!("clip_{idx}")
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn is_clip_loop_seamless(tracks: &[BoneTrack]) -> bool {
    for track in tracks {
        if track.keyframes.len() >= 2 {
            let first = track.keyframes.first().unwrap();
            let last = track.keyframes.last().unwrap();
            let q0 = Quat::from_array(first.rotation_quat).normalize();
            let q1 = Quat::from_array(last.rotation_quat).normalize();
            if q0.dot(q1).abs() < 0.992 {
                return false;
            }
            let pos_err = (first.translation[0] - last.translation[0]).abs()
                + (first.translation[1] - last.translation[1]).abs()
                + (first.translation[2] - last.translation[2]).abs();
            if pos_err > 0.25 {
                return false;
            }
        }
    }
    true
}

/// Per-bone timestamp collector preserving endpoints, step-jump boundary pairs,
/// and all original keys without silently subsampling fast motions to 32 uniform points.
pub(crate) fn collect_bone_candidate_times(
    anim: &GlbAnimationClip,
    joint_node_idx: usize,
    dur: f32,
) -> Vec<f32> {
    let mut times = vec![0.0f32, dur];

    for ch in &anim.channels {
        if ch.joint_node_idx != joint_node_idx {
            continue;
        }
        for &t in &ch.times {
            let tc = t.clamp(0.0, dur);
            if ch.interpolation == GlbAnimInterpolation::Step && tc > 0.0 {
                let mut previous = tc.next_down();
                while previous > 0.0 && previous / dur >= tc / dur {
                    previous = previous.next_down();
                }
                times.push(previous);
            }
            times.push(tc);
        }
    }
    times.sort_by(|a, b| a.total_cmp(b));
    times.dedup();
    times
}

pub(crate) fn sample_surfel_tracks(
    joints: &[GlbJointSpec],
    bone_ids: &[String],
    node_to_joint: &HashMap<usize, usize>,
    active_sample_scale: &[Vec3],
    is_rest_hidden: &[bool],
    anim: &GlbAnimationClip,
    scale: f32,
) -> Vec<BoneTrack> {
    let dur = anim.duration_sec.max(1.0 / 60.0);
    // A joint holds only if every channel is stepped. Enumerating the table keeps the
    // original sorted, deduplicated joint order even for interleaved input channels.
    let mut easing = vec![None; joints.len()];
    for channel in &anim.channels {
        if let Some(&ji) = node_to_joint.get(&channel.joint_node_idx) {
            let kind = easing[ji].get_or_insert(EasingKind::StepHold);
            if channel.interpolation != GlbAnimInterpolation::Step {
                *kind = EasingKind::Linear;
            }
        }
    }
    let mut params = Vec::new();
    let mut tracks = Vec::new();
    for (ji, kind) in easing.iter().copied().enumerate() {
        let Some(kind) = kind else { continue };
        let joint = &joints[ji];
        params.push((
            ji,
            Vec3::from_array(joint.rest_translation),
            Quat::from_array(joint.rest_rotation).normalize().inverse(),
            active_sample_scale[ji],
            kind,
        ));
        tracks.push(BoneTrack {
            bone_id: bone_ids[ji].clone(),
            keyframes: Vec::new(),
        });
    }
    if !tracks.is_empty() {
        for (&(ji, rest_t, rest_r_inv, ref_s, easing), track) in params.iter().zip(&mut tracks) {
            let bone_times = collect_bone_candidate_times(anim, joints[ji].node_idx, dur);
            track.keyframes.reserve(bone_times.len());
            for t_sec in bone_times {
                let locals = sample_joint_locals(joints, anim, t_sec);
                let (at, ar, a_s) = locals[ji];
                let mut dq = (rest_r_inv * ar).normalize();
                if let Some(prev) = track.keyframes.last() {
                    if Quat::from_array(prev.rotation_quat).dot(dq) < 0.0 {
                        dq = -dq;
                    }
                }
                track.keyframes.push(BoneKeyframe {
                    t: (t_sec / dur).clamp(0.0, 1.0),
                    translation: ((at - rest_t) * scale).to_array(),
                    rotation_quat: dq.to_array(),
                    scale: [
                        safe_scale_ratio(a_s.x, ref_s.x),
                        safe_scale_ratio(a_s.y, ref_s.y),
                        safe_scale_ratio(a_s.z, ref_s.z),
                    ],
                    easing,
                    ..Default::default()
                });
            }
        }
    }
    // Keep rest-hidden toggle bones (rest_scale == 0 in glTF) hidden in clips that omit them.
    for (ji, &hidden) in is_rest_hidden.iter().enumerate() {
        if hidden && easing[ji].is_none() && active_sample_scale[ji].abs().max_element() > 1e-5 {
            tracks.push(BoneTrack {
                bone_id: bone_ids[ji].clone(),
                keyframes: vec![
                    BoneKeyframe {
                        t: 0.0,
                        scale: [0.0, 0.0, 0.0],
                        easing: EasingKind::StepHold,
                        ..Default::default()
                    },
                    BoneKeyframe {
                        t: 1.0,
                        scale: [0.0, 0.0, 0.0],
                        easing: EasingKind::StepHold,
                        ..Default::default()
                    },
                ],
            });
        }
    }
    tracks
}

/// Mode `Parts`: partitions skinned triangles by dominant joint weight, rasterizes each bone
/// in joint-local space into its own compact `SparseSurfaceVolume` brick, and emits a
/// topologically sorted multi-bone `RigTemplate` plus `MotionClip3D` tracks for every glTF clip.
pub fn bake_animated_glb_parts(
    glb: &LoadedAnimatedGlb,
    base_id: &str,
    max_resolution: u16,
) -> (Vec<VoxelBrickAsset>, RigTemplate, BakeMeshReport) {
    let res = max_resolution.clamp(16, 384) as f32;
    let rest_locals: Vec<(Vec3, Quat, Vec3)> = glb
        .joints
        .iter()
        .map(|j| {
            (
                Vec3::from_array(j.rest_translation),
                Quat::from_array(j.rest_rotation).normalize(),
                Vec3::from_array(j.rest_scale),
            )
        })
        .collect();
    let rest_worlds = compute_joint_world_mats(&glb.joints, &rest_locals);
    let rest_skin_mats: Vec<Mat4> = glb
        .joints
        .iter()
        .enumerate()
        .map(|(ji, j)| rest_worlds[ji] * j.inverse_bind_matrix)
        .collect();
    let rest_world_tris = skin_triangles(&glb.skinned_tris, &rest_skin_mats);

    let (rest_bmin, rest_bmax) = if !rest_world_tris.is_empty() {
        bbox_of_tris(&rest_world_tris)
    } else {
        bbox_of_tris(&glb.base_mesh.triangles)
    };
    let extent = (rest_bmax - rest_bmin).max(Vec3::splat(1e-4));
    let scale = (res - 2.0) / extent.max_element();
    let origin_offset = Vec3::new(
        0.5 * (rest_bmin.x + rest_bmax.x),
        0.5 * (rest_bmin.y + rest_bmax.y),
        rest_bmin.z,
    );

    let joint_count = glb.joints.len();
    let mut per_joint_tris: Vec<Vec<BakedTriangle>> = vec![Vec::new(); joint_count];
    for (st, wtri) in glb.skinned_tris.iter().zip(rest_world_tris.iter()) {
        let dom_j = tri_dominant_joint(st, joint_count);
        let inv_w = rest_worlds[dom_j].inverse();
        let p0 = inv_w.transform_point3(wtri.pos[0]);
        let p1 = inv_w.transform_point3(wtri.pos[1]);
        let p2 = inv_w.transform_point3(wtri.pos[2]);
        let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Z);
        per_joint_tris[dom_j].push(BakedTriangle {
            pos: [p0, p1, p2],
            norm: [
                inv_w.transform_vector3(wtri.norm[0]).normalize_or(face_n),
                inv_w.transform_vector3(wtri.norm[1]).normalize_or(face_n),
                inv_w.transform_vector3(wtri.norm[2]).normalize_or(face_n),
            ],
            ..wtri.clone()
        });
    }

    let bone_ids = unique_bone_ids(&glb.joints);
    let mut bricks = Vec::new();
    let mut rig_bones = Vec::with_capacity(joint_count);
    let mut total_occ_blocks = 0usize;
    let mut total_macro_blocks = 0usize;
    let mut total_active_voxels = 0usize;

    for (ji, j) in glb.joints.iter().enumerate() {
        let rest_offset = if j.parent_joint_idx.is_none() {
            (Vec3::from_array(j.rest_translation) - origin_offset) * scale
        } else {
            Vec3::from_array(j.rest_translation) * scale
        };

        let tris = &per_joint_tris[ji];
        let visual = if tris.is_empty() {
            BoneVisual::Empty
        } else {
            let (jmin, jmax) = bbox_of_tris(tris);
            let j_ext = (jmax - jmin).max(Vec3::splat(1e-4));
            let dims = [
                ((j_ext.x * scale).ceil() as u16)
                    .saturating_add(2)
                    .clamp(4, 384),
                ((j_ext.y * scale).ceil() as u16)
                    .saturating_add(2)
                    .clamp(4, 384),
                ((j_ext.z * scale).ceil() as u16)
                    .saturating_add(2)
                    .clamp(4, 384),
            ];
            let orig_vox = (Vec3::ZERO - jmin) * scale + Vec3::splat(1.0);
            let pivot = [
                orig_vox.x / dims[0] as f32,
                orig_vox.y / dims[1] as f32,
                orig_vox.z / dims[2] as f32,
            ];
            let brick_id = format!("{base_id}_b{ji}");
            let (frame, occ_blk, tot_blk, active) = rasterize_sparse_frame(&RasterizeParams {
                tris,
                textures: &glb.base_mesh.textures,
                bmin: jmin,
                dims,
                scale,
                frame_name: "surface_0",
            });
            total_occ_blocks += occ_blk;
            total_macro_blocks += tot_blk;
            total_active_voxels += active;
            bricks.push(VoxelBrickAsset {
                id: brick_id.clone(),
                dims,
                pivot,
                frames: vec![frame],
            });
            BoneVisual::Brick {
                brick_id,
                default_frame: 0,
            }
        };

        rig_bones.push(RigBoneSpec {
            id: bone_ids[ji].clone(),
            parent_index: j.parent_joint_idx.map(|p| p as u16),
            rest_offset: rest_offset.to_array(),
            rest_rotation_quat: Quat::from_array(j.rest_rotation).normalize().to_array(),
            rest_scale: j.rest_scale,
            visual,
        });
    }

    let mut clips = Vec::with_capacity(glb.animations.len());
    let mut anim_reports = Vec::with_capacity(glb.animations.len());
    let ref_scales: Vec<Vec3> = glb
        .joints
        .iter()
        .map(|j| Vec3::from_array(j.rest_scale))
        .collect();
    let node_to_joint = glb
        .joints
        .iter()
        .enumerate()
        .map(|(i, joint)| (joint.node_idx, i))
        .collect();
    for (ci, anim) in glb.animations.iter().enumerate() {
        let dur = anim.duration_sec.max(1.0 / 60.0);
        let clip_id = sanitize_clip_id(&anim.name, ci);
        let mut tracks = sample_surfel_tracks(
            &glb.joints,
            &bone_ids,
            &node_to_joint,
            &ref_scales,
            &[],
            anim,
            scale,
        );
        anim_reports.push(super::sampling::adapt(
            &rig_bones,
            &mut tracks,
            anim,
            &clip_id,
            scale,
        ));

        let mode = if is_clip_loop_seamless(&tracks) {
            LoopMode::Loop
        } else {
            LoopMode::Once
        };
        clips.push(MotionClip3D {
            id: clip_id,
            duration_ms: (dur * 1000.0).round().max(16.0) as u32,
            mode,
            art_tick_hz: 0,
            tracks,
        });
    }

    let rig = RigTemplate {
        id: format!("{base_id}_rig"),
        walk_reference_speed: 1.0,
        bones: rig_bones,
        clips,
        sockets: Vec::new(),
        extensions: None,
    };

    let overall_dims = [
        ((extent.x * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.y * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.z * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
    ];
    let occupancy_ratio = if total_macro_blocks > 0 {
        total_occ_blocks as f32 / total_macro_blocks as f32
    } else {
        0.0
    };
    let report = BakeMeshReport {
        brick_dims: overall_dims,
        macro_grid_dims: [
            overall_dims[0].div_ceil(8),
            overall_dims[1].div_ceil(8),
            overall_dims[2].div_ceil(8),
        ],
        occupied_blocks: total_occ_blocks,
        total_blocks: total_macro_blocks,
        active_voxels: total_active_voxels,
        occupancy_ratio,
        surfel_count: 0,
        surfel_skinned_joints: 0,
        surfel_vram_bytes: 0,
        surfel_lod_tiers: 0,
        surfel_coverage_ratio: 0.0,
        anim_report: Some(AnimImportReport {
            clips: anim_reports,
            unsupported_channels: glb.unsupported_channels.clone(),
        }),
    };
    (bricks, rig, report)
}

/// Mode `Frames`: evaluates linear-blend skinning across every clip at `bake_fps`, rasterizes
/// each pose onto a shared union bounding box into `VoxelBrickAsset.frames`, and emits stepped
/// `MotionClip3D` tracks switching `frame_index` cleanly.
pub fn bake_animated_glb_frames(
    glb: &LoadedAnimatedGlb,
    brick_id: &str,
    max_resolution: u16,
    bake_fps: f32,
) -> (VoxelBrickAsset, RigTemplate, BakeMeshReport) {
    let fps = bake_fps.clamp(1.0, 60.0);
    let res = max_resolution.clamp(16, 384) as f32;

    struct PosedClipSample {
        clip_id: String,
        duration_ms: u32,
        start_frame: usize,
        frame_count: usize,
    }

    let mut posed_frames: Vec<(String, Vec<BakedTriangle>)> = Vec::new();
    let mut clip_meta: Vec<PosedClipSample> = Vec::new();

    if glb.animations.is_empty() || glb.skinned_tris.is_empty() || glb.joints.is_empty() {
        posed_frames.push(("frame_0".into(), glb.base_mesh.triangles.clone()));
    } else {
        for (ci, anim) in glb.animations.iter().enumerate() {
            let dur = anim.duration_sec.max(1.0 / 60.0);
            let frame_count = ((dur * fps).round() as usize).clamp(2, 64);
            let clip_id = sanitize_clip_id(&anim.name, ci);
            let start_frame = posed_frames.len();
            for fi in 0..frame_count {
                let u = fi as f32 / (frame_count - 1) as f32;
                let t_sec = u * dur;
                let locals = sample_joint_locals(&glb.joints, anim, t_sec);
                let worlds = compute_joint_world_mats(&glb.joints, &locals);
                let skin_mats: Vec<Mat4> = glb
                    .joints
                    .iter()
                    .enumerate()
                    .map(|(ji, j)| worlds[ji] * j.inverse_bind_matrix)
                    .collect();
                let tris = skin_triangles(&glb.skinned_tris, &skin_mats);
                posed_frames.push((format!("{clip_id}_{fi}"), tris));
            }
            clip_meta.push(PosedClipSample {
                clip_id,
                duration_ms: (dur * 1000.0).round().max(16.0) as u32,
                start_frame,
                frame_count,
            });
        }
    }

    let mut ubmin = Vec3::splat(f32::INFINITY);
    let mut ubmax = Vec3::splat(f32::NEG_INFINITY);
    for (_, tris) in &posed_frames {
        let (bmin, bmax) = bbox_of_tris(tris);
        ubmin = ubmin.min(bmin);
        ubmax = ubmax.max(bmax);
    }
    if !ubmin.x.is_finite() {
        ubmin = Vec3::ZERO;
        ubmax = Vec3::ONE;
    }

    let extent = (ubmax - ubmin).max(Vec3::splat(1e-4));
    let scale = (res - 2.0) / extent.max_element();
    let dims = [
        ((extent.x * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.y * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.z * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
    ];

    let mut frames = Vec::with_capacity(posed_frames.len());
    let mut total_occ = 0usize;
    let mut total_blk = 0usize;
    let mut total_active = 0usize;
    for (name, tris) in &posed_frames {
        let (frame, occ, tot, active) = rasterize_sparse_frame(&RasterizeParams {
            tris,
            textures: &glb.base_mesh.textures,
            bmin: ubmin,
            dims,
            scale,
            frame_name: name,
        });
        total_occ += occ;
        total_blk += tot;
        total_active += active;
        frames.push(frame);
    }

    let mut clips = Vec::with_capacity(clip_meta.len());
    let tick_hz = fps.round().clamp(1.0, 60.0) as u8;
    for cm in clip_meta {
        let keyframes: Vec<BoneKeyframe> = (0..cm.frame_count)
            .map(|fi| {
                let u = fi as f32 / (cm.frame_count - 1).max(1) as f32;
                BoneKeyframe {
                    t: u,
                    frame_index: (cm.start_frame + fi).min(u16::MAX as usize) as u16,
                    easing: EasingKind::StepHold,
                    ..Default::default()
                }
            })
            .collect();
        clips.push(MotionClip3D {
            id: cm.clip_id,
            duration_ms: cm.duration_ms,
            mode: LoopMode::Loop,
            art_tick_hz: tick_hz,
            tracks: vec![BoneTrack {
                bone_id: "root".into(),
                keyframes,
            }],
        });
    }

    let rig = RigTemplate {
        id: format!("{brick_id}_rig"),
        walk_reference_speed: 1.0,
        bones: vec![RigBoneSpec {
            id: "root".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: brick_id.into(),
                default_frame: 0,
            },
        }],
        clips,
        sockets: Vec::new(),
        extensions: None,
    };

    let brick = VoxelBrickAsset {
        id: brick_id.into(),
        dims,
        pivot: [0.5, 0.5, 0.0],
        frames,
    };
    let report = BakeMeshReport {
        brick_dims: dims,
        macro_grid_dims: [
            dims[0].div_ceil(8),
            dims[1].div_ceil(8),
            dims[2].div_ceil(8),
        ],
        occupied_blocks: total_occ,
        total_blocks: total_blk,
        active_voxels: total_active,
        occupancy_ratio: if total_blk > 0 {
            total_occ as f32 / total_blk as f32
        } else {
            0.0
        },
        surfel_count: 0,
        surfel_skinned_joints: 0,
        surfel_vram_bytes: 0,
        surfel_lod_tiers: 0,
        surfel_coverage_ratio: 0.0,
        anim_report: None,
    };
    (brick, rig, report)
}
