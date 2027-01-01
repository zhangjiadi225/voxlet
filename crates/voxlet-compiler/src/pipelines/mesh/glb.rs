use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use image::RgbaImage;
use serde_json::Value;

use super::authoring::{static_pose, AuthoringMetadata};
use super::obj::load_obj_mesh;
use super::types::{
    AlphaMode, BakedTriangle, GlbAnimChannel, GlbAnimInterpolation, GlbAnimProperty,
    GlbAnimationClip, GlbJointSpec, LoadedAnimatedGlb, LoadedMesh, SkinnedBakedTriangle,
    TriangleProvenance,
};
use crate::importers::ImportError;
use crate::pack::CompileError;

/// Proper +90 deg rotation around +X mapping glTF Y-up `(x, y, z)` -> Voxlet Z-up `(x, -z, y)`.
#[inline]
pub(super) fn gltf_to_voxlet_vec(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

#[inline]
fn gltf_to_voxlet_quat(q: Quat) -> Quat {
    let qn = q.normalize();
    Quat::from_xyzw(qn.x, -qn.z, qn.y, qn.w).normalize()
}

#[inline]
fn gltf_to_voxlet_scale(s: Vec3) -> Vec3 {
    Vec3::new(s.x, s.z, s.y)
}

#[inline]
fn gltf_to_voxlet_mat4(m: Mat4) -> Mat4 {
    let r = Mat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0, // col 0
        0.0, 0.0, 1.0, 0.0, // col 1: (0, 1, 0) -> (0, 0, 1)
        0.0, -1.0, 0.0, 0.0, // col 2: (0, 0, 1) -> (0, -1, 0)
        0.0, 0.0, 0.0, 1.0, // col 3
    ]);
    r * m * r.transpose()
}

fn parse_node_trs(node: &Value) -> (Vec3, Quat, Vec3) {
    if let Some(arr) = node["matrix"].as_array().filter(|a| a.len() == 16) {
        let mut m = [0.0f32; 16];
        for (i, v) in arr.iter().enumerate() {
            m[i] = v.as_f64().unwrap_or(0.0) as f32;
        }
        let (s, r, t) = Mat4::from_cols_array(&m).to_scale_rotation_translation();
        return (t, r.normalize(), s);
    }
    let t = node["translation"]
        .as_array()
        .filter(|a| a.len() == 3)
        .map(|a| {
            Vec3::new(
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
                a[2].as_f64().unwrap_or(0.0) as f32,
            )
        })
        .unwrap_or(Vec3::ZERO);
    let r = node["rotation"]
        .as_array()
        .filter(|a| a.len() == 4)
        .map(|a| {
            Quat::from_xyzw(
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
                a[2].as_f64().unwrap_or(0.0) as f32,
                a[3].as_f64().unwrap_or(1.0) as f32,
            )
            .normalize()
        })
        .unwrap_or(Quat::IDENTITY);
    let s = node["scale"]
        .as_array()
        .filter(|a| a.len() == 3)
        .map(|a| {
            Vec3::new(
                a[0].as_f64().unwrap_or(1.0) as f32,
                a[1].as_f64().unwrap_or(1.0) as f32,
                a[2].as_f64().unwrap_or(1.0) as f32,
            )
        })
        .unwrap_or(Vec3::ONE);
    (t, r, s)
}

fn parse_node_local_mat(node: &Value) -> Mat4 {
    if let Some(arr) = node["matrix"].as_array().filter(|a| a.len() == 16) {
        let mut m = [0.0f32; 16];
        for (i, v) in arr.iter().enumerate() {
            m[i] = v.as_f64().unwrap_or(0.0) as f32;
        }
        return Mat4::from_cols_array(&m);
    }
    let (t, r, s) = parse_node_trs(node);
    Mat4::from_scale_rotation_translation(s, r, t)
}

struct GlbBufferReader<'a> {
    buffer_views: Option<&'a Vec<Value>>,
    accessors: Option<&'a Vec<Value>>,
    bin_slice: &'a [u8],
}

impl<'a> GlbBufferReader<'a> {
    fn view_slice(&self, bv_idx: usize) -> Option<&'a [u8]> {
        let bv = self.buffer_views?.get(bv_idx)?;
        let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = bv["byteLength"].as_u64()? as usize;
        self.bin_slice.get(off..off + len)
    }

    fn accessor_meta(
        &self,
        acc_idx: usize,
        default_stride: usize,
    ) -> Option<(&'a [u8], usize, usize, usize, u64)> {
        let acc = self.accessors?.get(acc_idx)?;
        let bv_idx = acc["bufferView"].as_u64().map(|v| v as usize)?;
        let raw = self.view_slice(bv_idx)?;
        let base_off = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let comp = acc["componentType"].as_u64().unwrap_or(5126);
        let stride = self
            .buffer_views
            .and_then(|bvs| bvs.get(bv_idx))
            .and_then(|bv| bv["byteStride"].as_u64())
            .map(|s| s as usize)
            .unwrap_or(default_stride);
        Some((raw, base_off, count, stride, comp))
    }

    fn read_f32_scalars(&self, acc_idx: usize) -> Vec<f32> {
        let Some((raw, base_off, count, stride, _)) = self.accessor_meta(acc_idx, 4) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            if o + 4 > raw.len() {
                break;
            }
            out.push(f32::from_le_bytes(raw[o..o + 4].try_into().unwrap()));
        }
        out
    }

    fn read_f32_vec2(&self, acc_idx: usize) -> Vec<Vec2> {
        let Some((raw, base_off, count, stride, _)) = self.accessor_meta(acc_idx, 8) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            if o + 8 > raw.len() {
                break;
            }
            let u = f32::from_le_bytes(raw[o..o + 4].try_into().unwrap());
            let v = f32::from_le_bytes(raw[o + 4..o + 8].try_into().unwrap());
            out.push(Vec2::new(u, 1.0 - v)); // glTF top-left UV origin -> bottom-left for sample_tex
        }
        out
    }

    fn read_f32_vec3(&self, acc_idx: usize) -> Vec<Vec3> {
        let Some((raw, base_off, count, stride, _)) = self.accessor_meta(acc_idx, 12) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            if o + 12 > raw.len() {
                break;
            }
            let x = f32::from_le_bytes(raw[o..o + 4].try_into().unwrap());
            let y = f32::from_le_bytes(raw[o + 4..o + 8].try_into().unwrap());
            let z = f32::from_le_bytes(raw[o + 8..o + 12].try_into().unwrap());
            out.push(Vec3::new(x, y, z));
        }
        out
    }

    fn read_indices(&self, acc_idx: usize) -> Vec<usize> {
        let Some((raw, base_off, count, _, comp)) = self.accessor_meta(acc_idx, 2) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            match comp {
                5121 => {
                    if base_off + i < raw.len() {
                        out.push(raw[base_off + i] as usize);
                    }
                }
                5123 => {
                    let o = base_off + i * 2;
                    if o + 2 <= raw.len() {
                        out.push(u16::from_le_bytes(raw[o..o + 2].try_into().unwrap()) as usize);
                    }
                }
                5125 => {
                    let o = base_off + i * 4;
                    if o + 4 <= raw.len() {
                        out.push(u32::from_le_bytes(raw[o..o + 4].try_into().unwrap()) as usize);
                    }
                }
                _ => break,
            }
        }
        out
    }

    fn read_mat4_vec(&self, acc_idx: usize) -> Vec<Mat4> {
        let Some((raw, base_off, count, stride, _)) = self.accessor_meta(acc_idx, 64) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            if o + 64 > raw.len() {
                break;
            }
            let mut m = [0.0f32; 16];
            for (k, slot) in m.iter_mut().enumerate() {
                let fo = o + k * 4;
                *slot = f32::from_le_bytes(raw[fo..fo + 4].try_into().unwrap());
            }
            out.push(Mat4::from_cols_array(&m));
        }
        out
    }

    fn read_u16_vec4(&self, acc_idx: usize) -> Vec<[u16; 4]> {
        let Some(acc) = self.accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let comp = acc["componentType"].as_u64().unwrap_or(5121);
        let default_stride = if comp == 5123 { 8 } else { 4 };
        let Some((raw, base_off, count, stride, comp)) =
            self.accessor_meta(acc_idx, default_stride)
        else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            if comp == 5123 {
                if o + 8 > raw.len() {
                    break;
                }
                out.push([
                    u16::from_le_bytes([raw[o], raw[o + 1]]),
                    u16::from_le_bytes([raw[o + 2], raw[o + 3]]),
                    u16::from_le_bytes([raw[o + 4], raw[o + 5]]),
                    u16::from_le_bytes([raw[o + 6], raw[o + 7]]),
                ]);
            } else {
                if o + 4 > raw.len() {
                    break;
                }
                out.push([
                    raw[o] as u16,
                    raw[o + 1] as u16,
                    raw[o + 2] as u16,
                    raw[o + 3] as u16,
                ]);
            }
        }
        out
    }

    fn read_f32_vec4(&self, acc_idx: usize) -> Vec<[f32; 4]> {
        let Some(acc) = self.accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let comp = acc["componentType"].as_u64().unwrap_or(5126);
        let default_stride = match comp {
            5121 => 4,
            5123 => 8,
            _ => 16,
        };
        let Some((raw, base_off, count, stride, comp)) =
            self.accessor_meta(acc_idx, default_stride)
        else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            match comp {
                5121 => {
                    if o + 4 > raw.len() {
                        break;
                    }
                    out.push([
                        raw[o] as f32 / 255.0,
                        raw[o + 1] as f32 / 255.0,
                        raw[o + 2] as f32 / 255.0,
                        raw[o + 3] as f32 / 255.0,
                    ]);
                }
                5123 => {
                    if o + 8 > raw.len() {
                        break;
                    }
                    out.push([
                        u16::from_le_bytes([raw[o], raw[o + 1]]) as f32 / 65535.0,
                        u16::from_le_bytes([raw[o + 2], raw[o + 3]]) as f32 / 65535.0,
                        u16::from_le_bytes([raw[o + 4], raw[o + 5]]) as f32 / 65535.0,
                        u16::from_le_bytes([raw[o + 6], raw[o + 7]]) as f32 / 65535.0,
                    ]);
                }
                _ => {
                    if o + 16 > raw.len() {
                        break;
                    }
                    out.push([
                        f32::from_le_bytes(raw[o..o + 4].try_into().unwrap()),
                        f32::from_le_bytes(raw[o + 4..o + 8].try_into().unwrap()),
                        f32::from_le_bytes(raw[o + 8..o + 12].try_into().unwrap()),
                        f32::from_le_bytes(raw[o + 12..o + 16].try_into().unwrap()),
                    ]);
                }
            }
        }
        out
    }

    fn read_color_vec4(&self, acc_idx: usize) -> Vec<[f32; 4]> {
        let Some(acc) = self.accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let is_vec3 = acc["type"].as_str() == Some("VEC3");
        let ncomp = if is_vec3 { 3 } else { 4 };
        let comp = acc["componentType"].as_u64().unwrap_or(5126);
        let elem_sz = match comp {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        let default_stride = ncomp * elem_sz;
        let Some((raw, base_off, count, stride, comp)) =
            self.accessor_meta(acc_idx, default_stride)
        else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            if o + default_stride > raw.len() {
                break;
            }
            let read_c = |ci: usize| -> f32 {
                if ci >= ncomp {
                    return 1.0;
                }
                let co = o + ci * elem_sz;
                match comp {
                    5121 => raw[co] as f32 / 255.0,
                    5123 => u16::from_le_bytes([raw[co], raw[co + 1]]) as f32 / 65535.0,
                    _ => f32::from_le_bytes(raw[co..co + 4].try_into().unwrap()),
                }
            };
            out.push([read_c(0), read_c(1), read_c(2), read_c(3)]);
        }
        out
    }
}

fn push_transformed(
    out: &mut Vec<BakedTriangle>,
    local_tris: &[SkinnedBakedTriangle],
    wm: Mat4,
    static_normal: Option<Mat3>,
) -> bool {
    let upper = Mat3::from_mat4(wm);
    let det = upper.determinant();
    let mirrored = det < 0.0;
    let nmat = static_normal.unwrap_or_else(|| {
        if det.abs() > 1e-6 {
            upper.inverse().transpose()
        } else {
            Mat3::IDENTITY
        }
    });
    for st in local_tris {
        let tri = &st.tri;
        let p0 = gltf_to_voxlet_vec(wm.transform_point3(tri.pos[0]));
        let mut p1 = gltf_to_voxlet_vec(wm.transform_point3(tri.pos[1]));
        let mut p2 = gltf_to_voxlet_vec(wm.transform_point3(tri.pos[2]));
        let mut uv1 = tri.uv[1];
        let mut uv2 = tri.uv[2];
        let mut col1 = tri.color[1];
        let mut col2 = tri.color[2];
        let mut raw_n1 = tri.norm[1];
        let mut raw_n2 = tri.norm[2];
        if mirrored {
            std::mem::swap(&mut p1, &mut p2);
            std::mem::swap(&mut uv1, &mut uv2);
            std::mem::swap(&mut col1, &mut col2);
            std::mem::swap(&mut raw_n1, &mut raw_n2);
        }
        let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Z);
        let n0 = gltf_to_voxlet_vec(nmat * tri.norm[0]).normalize_or(face_n);
        let n1 = gltf_to_voxlet_vec(nmat * raw_n1).normalize_or(face_n);
        let n2 = gltf_to_voxlet_vec(nmat * raw_n2).normalize_or(face_n);
        out.push(BakedTriangle {
            pos: [p0, p1, p2],
            norm: [n0, n1, n2],
            uv: [tri.uv[0], uv1, uv2],
            color: [tri.color[0], col1, col2],
            ..tri.clone()
        });
    }
    mirrored
}

fn push_skinned(
    out: &mut Vec<BakedTriangle>,
    local_tris: &[SkinnedBakedTriangle],
    joint_mats: &[Mat4],
) {
    for st in local_tris {
        let tri = &st.tri;
        let mut wp = [Vec3::ZERO; 3];
        let mut wn = [Vec3::ZERO; 3];
        for k in 0..3 {
            let w = st.weights[k];
            let wsum = w[0] + w[1] + w[2] + w[3];
            if wsum <= 1e-5 {
                wp[k] = gltf_to_voxlet_vec(tri.pos[k]);
                wn[k] = gltf_to_voxlet_vec(tri.norm[k]);
            } else {
                let inv_s = 1.0 / wsum;
                let mut p_acc = Vec3::ZERO;
                let mut n_acc = Vec3::ZERO;
                for j in 0..4 {
                    if w[j] <= 1e-5 {
                        continue;
                    }
                    let jm = joint_mats
                        .get(st.joints[k][j] as usize)
                        .copied()
                        .unwrap_or(Mat4::IDENTITY);
                    let wf = w[j] * inv_s;
                    p_acc += jm.transform_point3(tri.pos[k]) * wf;
                    n_acc += jm.transform_vector3(tri.norm[k]) * wf;
                }
                wp[k] = gltf_to_voxlet_vec(p_acc);
                wn[k] = gltf_to_voxlet_vec(n_acc);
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
}

#[derive(Clone, Copy)]
struct JointAnimAdjust {
    anc_m: Option<Mat4>,
    parent_scale: f32,
    local_absorb: f32,
}

fn push_voxlet_skinned_tris(
    out: &mut Vec<SkinnedBakedTriangle>,
    local_tris: &[SkinnedBakedTriangle],
    pre_m: Mat4,
    remap: Option<&[u16]>,
    rigid_joint: Option<u16>,
    node_idx: usize,
) {
    let apply_pre = !pre_m.abs_diff_eq(Mat4::IDENTITY, 1e-5);
    let nmat = if apply_pre {
        let upper = Mat3::from_mat4(pre_m);
        if upper.determinant().abs() > 1e-6 {
            upper.inverse().transpose()
        } else {
            Mat3::IDENTITY
        }
    } else {
        Mat3::IDENTITY
    };

    for st in local_tris {
        let (rp0, rp1, rp2) = if apply_pre {
            (
                pre_m.transform_point3(st.tri.pos[0]),
                pre_m.transform_point3(st.tri.pos[1]),
                pre_m.transform_point3(st.tri.pos[2]),
            )
        } else {
            (st.tri.pos[0], st.tri.pos[1], st.tri.pos[2])
        };
        let p0 = gltf_to_voxlet_vec(rp0);
        let p1 = gltf_to_voxlet_vec(rp1);
        let p2 = gltf_to_voxlet_vec(rp2);
        let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Z);
        let xform_n = |n: Vec3| -> Vec3 {
            let rn = if apply_pre { nmat * n } else { n };
            gltf_to_voxlet_vec(rn).normalize_or(face_n)
        };
        let (joints, weights) = if let Some(rj) = rigid_joint {
            ([[rj, 0, 0, 0]; 3], [[1.0, 0.0, 0.0, 0.0]; 3])
        } else if let Some(rm) = remap {
            let remap_j = |js: [u16; 4]| -> [u16; 4] {
                [
                    rm.get(js[0] as usize).copied().unwrap_or(0),
                    rm.get(js[1] as usize).copied().unwrap_or(0),
                    rm.get(js[2] as usize).copied().unwrap_or(0),
                    rm.get(js[3] as usize).copied().unwrap_or(0),
                ]
            };
            (
                [
                    remap_j(st.joints[0]),
                    remap_j(st.joints[1]),
                    remap_j(st.joints[2]),
                ],
                st.weights,
            )
        } else {
            (st.joints, st.weights)
        };

        out.push(SkinnedBakedTriangle {
            tri: BakedTriangle {
                pos: [p0, p1, p2],
                norm: [
                    xform_n(st.tri.norm[0]),
                    xform_n(st.tri.norm[1]),
                    xform_n(st.tri.norm[2]),
                ],
                provenance: st
                    .tri
                    .provenance
                    .map(|tri| TriangleProvenance { node_idx, ..tri }),
                ..st.tri.clone()
            },
            joints,
            weights,
        });
    }
}

/// Parses a unified joint/rigid-node hierarchy into strictly topologically sorted Voxlet Z-up
/// `GlbJointSpec`s, pushing uniform positive rest scales down into child offsets and IBMs so
/// rasterized body parts preserve full world-scale resolution.
/// Returns `(sorted_joints, orig_joint_idx_to_sorted_idx, per_node_anim_adjust)`.
fn build_topological_joints(
    nodes: &[Value],
    node_parents: &[Option<usize>],
    joint_nodes: &[usize],
    ibms: &[Mat4],
) -> (Vec<GlbJointSpec>, Vec<u16>, HashMap<usize, JointAnimAdjust>) {
    let mut node_to_orig_idx: HashMap<usize, usize> = HashMap::new();
    for (orig_i, &ni) in joint_nodes.iter().enumerate() {
        node_to_orig_idx.entry(ni).or_insert(orig_i);
    }

    // Find nearest ancestor joint for each node in the unified table.
    let mut parent_orig_of: Vec<Option<usize>> = Vec::with_capacity(joint_nodes.len());
    for &ni in joint_nodes {
        let mut cur = node_parents.get(ni).copied().flatten();
        let mut found = None;
        let mut guard = 0usize;
        while let Some(p) = cur {
            if guard > nodes.len() {
                break;
            }
            guard += 1;
            if let Some(&orig_p) = node_to_orig_idx.get(&p) {
                found = Some(orig_p);
                break;
            }
            cur = node_parents.get(p).copied().flatten();
        }
        parent_orig_of.push(found);
    }

    // Compute depth-first topological order (parent always emitted before children).
    let n = joint_nodes.len();
    let mut state = vec![0u8; n]; // 0 = unvisited, 1 = visiting, 2 = done
    let mut order = Vec::with_capacity(n);

    fn visit(i: usize, parent_of: &[Option<usize>], state: &mut [u8], order: &mut Vec<usize>) {
        if state[i] != 0 {
            return;
        }
        state[i] = 1;
        if let Some(p) = parent_of[i] {
            if p < state.len() {
                visit(p, parent_of, state, order);
            }
        }
        state[i] = 2;
        order.push(i);
    }

    for i in 0..n {
        visit(i, &parent_orig_of, &mut state, &mut order);
    }

    let mut orig_to_sorted = vec![0u16; n];
    for (sorted_i, &orig_i) in order.iter().enumerate() {
        orig_to_sorted[orig_i] = sorted_i as u16;
    }

    let mut sorted_joints = Vec::with_capacity(n);
    let mut absorbed_scales = Vec::with_capacity(n);
    let mut anim_adjusts = HashMap::new();
    for &orig_i in &order {
        let ni = joint_nodes[orig_i];
        let node = &nodes[ni];
        let name = node["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("joint_{orig_i}"));
        let parent_joint_idx = parent_orig_of[orig_i].map(|p| orig_to_sorted[p] as usize);
        let parent_joint_node = parent_orig_of[orig_i].map(|p| joint_nodes[p]);
        let (mut t, mut r, mut s) = parse_node_trs(node);

        // Fold any non-joint static ancestor chain above `ni` (up to `parent_joint_node`, or scene
        // root when `parent_joint_node` is `None`) into rest TRS and remember it for animations.
        let mut anc_m = Mat4::IDENTITY;
        let mut cur = node_parents.get(ni).copied().flatten();
        let mut guard = 0usize;
        while cur != parent_joint_node {
            let Some(cn) = cur else {
                break;
            };
            if guard > nodes.len() {
                break;
            }
            guard += 1;
            anc_m = parse_node_local_mat(&nodes[cn]) * anc_m;
            cur = node_parents.get(cn).copied().flatten();
        }
        let folded_anc = if !anc_m.abs_diff_eq(Mat4::IDENTITY, 1e-5) {
            let combined = anc_m * Mat4::from_scale_rotation_translation(s, r, t);
            if combined.determinant().abs() > 1e-12 {
                let (cs, cr, ct) = combined.to_scale_rotation_translation();
                t = ct;
                r = cr.normalize();
                s = cs;
                Some(anc_m)
            } else if anc_m.determinant().abs() > 1e-12 {
                let (as_, ar, _) = anc_m.to_scale_rotation_translation();
                t = anc_m.transform_point3(t);
                r = (ar.normalize() * r).normalize();
                s = as_ * s;
                Some(anc_m)
            } else {
                None
            }
        } else {
            None
        };

        // Push uniform positive rest scales down the hierarchy (`W'_i(t) = W_i(t) * S(1 / c_i)`
        // and `IBM'_i = S(c_i) * IBM_i`) so `W'_i(t) * IBM'_i == W_i(t) * IBM_i` identically while
        // keeping every bone's local brick space at 1:1 world scale (avoiding 100x blocky bricks on
        // cm-exported armatures like `RobotExpressive.glb` or 100x oversized bricks on 0.01 rigs).
        let parent_scale = parent_joint_idx
            .map(|pi| absorbed_scales[pi])
            .unwrap_or(1.0);
        if parent_scale != 1.0 {
            t *= parent_scale;
        }
        let min_s = s.x.min(s.y).min(s.z);
        let max_s = s.x.max(s.y).max(s.z);
        let local_absorb = if min_s > 1e-5 && (max_s / min_s) <= 1.01 {
            let avg = (s.x + s.y + s.z) / 3.0;
            if (avg - 1.0).abs() > 1e-3 {
                avg
            } else {
                1.0
            }
        } else {
            1.0
        };
        if local_absorb != 1.0 {
            s /= local_absorb;
        }
        let self_scale = parent_scale * local_absorb;
        absorbed_scales.push(self_scale);

        if folded_anc.is_some() || parent_scale != 1.0 || local_absorb != 1.0 {
            anim_adjusts.insert(
                ni,
                JointAnimAdjust {
                    anc_m: folded_anc,
                    parent_scale,
                    local_absorb,
                },
            );
        }

        let mut ibm_gltf = ibms.get(orig_i).copied().unwrap_or(Mat4::IDENTITY);
        if (self_scale - 1.0).abs() > 1e-6 {
            ibm_gltf = Mat4::from_scale(Vec3::splat(self_scale)) * ibm_gltf;
        }
        sorted_joints.push(GlbJointSpec {
            node_idx: ni,
            name,
            parent_joint_idx,
            rest_translation: gltf_to_voxlet_vec(t).to_array(),
            rest_rotation: gltf_to_voxlet_quat(r).to_array(),
            rest_scale: gltf_to_voxlet_scale(s).to_array(),
            inverse_bind_matrix: gltf_to_voxlet_mat4(ibm_gltf),
        });
    }

    (sorted_joints, orig_to_sorted, anim_adjusts)
}

fn parse_animations(
    doc: &Value,
    reader: &GlbBufferReader<'_>,
    joint_nodes: &HashSet<usize>,
    anim_adjusts: &HashMap<usize, JointAnimAdjust>,
) -> (Vec<GlbAnimationClip>, Vec<String>) {
    let mut unsupported_channels = Vec::new();
    let Some(anims) = doc["animations"].as_array() else {
        return (Vec::new(), unsupported_channels);
    };
    let mut out = Vec::with_capacity(anims.len());
    for (ai, anim) in anims.iter().enumerate() {
        let name = anim["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("anim_{ai}"));
        let Some(samplers) = anim["samplers"].as_array() else {
            continue;
        };
        let Some(channels_arr) = anim["channels"].as_array() else {
            continue;
        };

        let mut duration_sec = 0.0f32;
        let mut channels = Vec::new();

        for ch in channels_arr {
            let Some(target_node) = ch["target"]["node"].as_u64().map(|v| v as usize) else {
                continue;
            };
            if !joint_nodes.is_empty() && !joint_nodes.contains(&target_node) {
                continue;
            }
            let property = match ch["target"]["path"].as_str().unwrap_or("") {
                "translation" => GlbAnimProperty::Translation,
                "rotation" => GlbAnimProperty::Rotation,
                "scale" => GlbAnimProperty::Scale,
                other => {
                    unsupported_channels.push(format!("{name}: node {target_node} path '{other}'"));
                    continue;
                }
            };
            let Some(samp_idx) = ch["sampler"].as_u64().map(|v| v as usize) else {
                continue;
            };
            let Some(samp) = samplers.get(samp_idx) else {
                continue;
            };
            let interpolation = match samp["interpolation"].as_str().unwrap_or("LINEAR") {
                "STEP" => GlbAnimInterpolation::Step,
                "CUBICSPLINE" => {
                    unsupported_channels.push(format!(
                        "{name}: node {target_node} CUBICSPLINE tangents approximated by keyframe values"
                    ));
                    GlbAnimInterpolation::CubicSpline
                }
                _ => GlbAnimInterpolation::Linear,
            };
            let Some(in_acc) = samp["input"].as_u64().map(|v| v as usize) else {
                continue;
            };
            let Some(out_acc) = samp["output"].as_u64().map(|v| v as usize) else {
                continue;
            };

            let times = reader.read_f32_scalars(in_acc);
            if times.is_empty() {
                continue;
            }
            let adj = anim_adjusts.get(&target_node).copied();
            let anc = adj.and_then(|a| a.anc_m);
            let anc_decomp = anc
                .filter(|m| m.determinant().abs() > 1e-12)
                .map(|m| m.to_scale_rotation_translation());
            let parent_scale = adj.map(|a| a.parent_scale).unwrap_or(1.0);
            let local_absorb = adj.map(|a| a.local_absorb).unwrap_or(1.0);

            let raw_values: Vec<[f32; 4]> = match property {
                GlbAnimProperty::Translation | GlbAnimProperty::Scale => reader
                    .read_f32_vec3(out_acc)
                    .into_iter()
                    .map(|v| [v.x, v.y, v.z, 0.0])
                    .collect(),
                GlbAnimProperty::Rotation => reader.read_f32_vec4(out_acc),
            };

            let values: Vec<[f32; 4]> = if interpolation == GlbAnimInterpolation::CubicSpline {
                // glTF CubicSpline stores [in_tangent, value, out_tangent] per keyframe.
                (0..times.len())
                    .filter_map(|ki| raw_values.get(ki * 3 + 1).copied())
                    .collect()
            } else {
                raw_values
            };

            if values.len() != times.len() {
                continue;
            }

            let converted: Vec<[f32; 4]> = values
                .into_iter()
                .map(|v| match property {
                    GlbAnimProperty::Translation => {
                        let mut p = Vec3::new(v[0], v[1], v[2]);
                        if let Some(m) = anc {
                            p = m.transform_point3(p);
                        }
                        p *= parent_scale;
                        let pv = gltf_to_voxlet_vec(p);
                        [pv.x, pv.y, pv.z, 0.0]
                    }
                    GlbAnimProperty::Rotation => {
                        let q = Quat::from_xyzw(v[0], v[1], v[2], v[3]).normalize();
                        let q = if let Some((_, ar, _)) = anc_decomp {
                            (ar.normalize() * q).normalize()
                        } else {
                            q
                        };
                        gltf_to_voxlet_quat(q).to_array()
                    }
                    GlbAnimProperty::Scale => {
                        let mut s = Vec3::new(v[0], v[1], v[2]);
                        if let Some((as_, _, _)) = anc_decomp {
                            s = as_ * s;
                        }
                        s /= local_absorb;
                        let sv = gltf_to_voxlet_scale(s);
                        [sv.x, sv.y, sv.z, 0.0]
                    }
                })
                .collect();

            if let Some(&last_t) = times.last() {
                duration_sec = duration_sec.max(last_t);
            }
            channels.push(GlbAnimChannel {
                joint_node_idx: target_node,
                property,
                interpolation,
                times,
                values: converted,
            });
        }

        if !channels.is_empty() {
            out.push(GlbAnimationClip {
                name,
                duration_sec: duration_sec.max(1.0 / 60.0),
                channels,
            });
        }
    }
    (out, unsupported_channels)
}

/// Parses a glTF 2.0 binary `.glb` buffer including topologically sorted skin joints,
/// bind-pose per-vertex skin weights, and embedded animations (all converted to Voxlet Z-up).
pub fn load_animated_glb_bytes(
    bytes: &[u8],
    label: &str,
) -> Result<LoadedAnimatedGlb, CompileError> {
    parse_animated_glb(bytes, label, None)
}

pub(super) fn parse_animated_glb(
    bytes: &[u8],
    label: &str,
    mut metadata: Option<&mut AuthoringMetadata>,
) -> Result<LoadedAnimatedGlb, CompileError> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err(CompileError::Import {
            path: label.into(),
            source: ImportError::Image("invalid GLB header".into()),
        });
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if version != 2 {
        return Err(CompileError::Import {
            path: label.into(),
            source: ImportError::Image(format!("unsupported GLB version {version}")),
        });
    }

    let mut cur = 12usize;
    let mut json_slice: &[u8] = &[];
    let mut bin_slice: &[u8] = &[];
    while cur + 8 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[cur..cur + 4].try_into().unwrap()) as usize;
        let kind = u32::from_le_bytes(bytes[cur + 4..cur + 8].try_into().unwrap());
        cur += 8;
        if cur + len > bytes.len() {
            break;
        }
        if kind == 0x4E4F534A {
            json_slice = &bytes[cur..cur + len];
        } else if kind == 0x004E4942 {
            bin_slice = &bytes[cur..cur + len];
        }
        cur += len;
    }

    let doc: Value = serde_json::from_slice(json_slice).map_err(|e| CompileError::Json {
        path: label.into(),
        message: e.to_string(),
    })?;

    let reader = GlbBufferReader {
        buffer_views: doc["bufferViews"].as_array(),
        accessors: doc["accessors"].as_array(),
        bin_slice,
    };

    let mut textures: Vec<RgbaImage> = Vec::new();
    let mut image_to_tex_idx: HashMap<usize, usize> = HashMap::new();
    if let Some(images) = doc["images"].as_array() {
        for (ii, im) in images.iter().enumerate() {
            if let Some(bv) = im["bufferView"].as_u64().map(|v| v as usize) {
                if let Some(raw) = reader.view_slice(bv) {
                    if let Ok(decoded) = image::load_from_memory(raw) {
                        let ti = textures.len();
                        textures.push(decoded.to_rgba8());
                        image_to_tex_idx.insert(ii, ti);
                    }
                }
            }
        }
    }

    struct PrimCandidate {
        mesh_idx: usize,
        v_cnt: usize,
        i_cnt: usize,
        bmin: Vec3,
        bmax: Vec3,
        signed_vol6: f64,
        out_dot: f64,
        is_outline_candidate: bool,
        tris: Vec<SkinnedBakedTriangle>,
    }
    let mesh_count = doc["meshes"].as_array().map(|a| a.len()).unwrap_or(0);
    let mut all_prim_candidates: Vec<PrimCandidate> = Vec::new();
    let mut mesh_prims: Vec<Vec<SkinnedBakedTriangle>> = vec![Vec::new(); mesh_count];
    let mut incomplete_attributes = HashMap::new();
    if let Some(meshes) = doc["meshes"].as_array() {
        for (mesh_idx, mesh) in meshes.iter().enumerate() {
            let Some(prims) = mesh["primitives"].as_array() else {
                continue;
            };
            for (prim_idx, prim) in prims.iter().enumerate() {
                let Some(pos_acc) = prim["attributes"]["POSITION"].as_u64().map(|v| v as usize)
                else {
                    continue;
                };
                let pos = reader.read_f32_vec3(pos_acc);
                let norm = prim["attributes"]["NORMAL"]
                    .as_u64()
                    .map(|v| reader.read_f32_vec3(v as usize))
                    .unwrap_or_default();
                let uv = prim["attributes"]["TEXCOORD_0"]
                    .as_u64()
                    .map(|v| reader.read_f32_vec2(v as usize))
                    .unwrap_or_default();
                let color_attr = prim["attributes"]["COLOR_0"]
                    .as_u64()
                    .map(|v| reader.read_color_vec4(v as usize))
                    .unwrap_or_default();
                let joints_attr = prim["attributes"]["JOINTS_0"]
                    .as_u64()
                    .map(|v| reader.read_u16_vec4(v as usize))
                    .unwrap_or_default();
                let weights_attr = prim["attributes"]["WEIGHTS_0"]
                    .as_u64()
                    .map(|v| reader.read_f32_vec4(v as usize))
                    .unwrap_or_default();
                if metadata.is_some() {
                    // The playback reader may stop at a truncated buffer view
                    // and fill missing corners with defaults. Refuse to bind them.
                    let expected =
                        doc["accessors"][pos_acc]["count"].as_u64().unwrap_or(0) as usize;
                    for (attr, decoded) in [
                        ("POSITION", pos.len()),
                        ("NORMAL", norm.len()),
                        ("TEXCOORD_0", uv.len()),
                        ("COLOR_0", color_attr.len()),
                        ("JOINTS_0", joints_attr.len()),
                        ("WEIGHTS_0", weights_attr.len()),
                    ] {
                        if prim["attributes"].get(attr).is_some() && decoded != expected {
                            incomplete_attributes
                                .entry(mesh_idx)
                                .or_insert_with(|| format!("incomplete {attr} data"));
                        }
                    }
                }
                let indices: Vec<usize> = prim["indices"]
                    .as_u64()
                    .map(|v| reader.read_indices(v as usize))
                    .unwrap_or_else(|| (0..pos.len()).collect());

                let mut base_color = [0.85f32, 0.85, 0.88, 1.0];
                let mut tex_idx: Option<usize> = None;
                let mut metallic_factor = 1.0f32;
                let mut roughness_factor = 1.0f32;
                let mut mr_texture_idx: Option<usize> = None;
                let mut emissive_factor = [0.0f32; 3];
                let mut emissive_texture_idx: Option<usize> = None;
                let mut uv_scale = Vec2::ONE;
                let mut uv_offset = Vec2::ZERO;
                let mut alpha_mode = AlphaMode::Opaque;
                let mut alpha_cutoff = 0.5f32;
                let mut is_glass = false;
                let mut double_sided = false;
                let mut is_unlit = false;

                let resolve_tex_idx = |tex_obj: &Value| -> Option<usize> {
                    let ti = tex_obj["index"].as_u64().map(|v| v as usize)?;
                    let src_i = doc["textures"]
                        .as_array()
                        .and_then(|ts| ts.get(ti))
                        .and_then(|t| t["source"].as_u64())
                        .map(|v| v as usize)?;
                    image_to_tex_idx.get(&src_i).copied()
                };

                if let Some(mi) = prim["material"].as_u64().map(|v| v as usize) {
                    if let Some(mat) = doc["materials"].as_array().and_then(|m| m.get(mi)) {
                        if let Some(map) = metadata.as_deref_mut() {
                            map.record(mesh_idx, prim_idx, mi, mat["name"].as_str());
                        }
                        // glTF 2.0 default baseColorFactor is [1, 1, 1, 1] when a material is bound.
                        base_color = [1.0, 1.0, 1.0, 1.0];
                        let exts = &mat["extensions"];
                        let is_unlit_or_mtoon = exts["KHR_materials_unlit"].is_object()
                            || exts["VRMC_materials_mtoon"].is_object();
                        is_unlit = is_unlit_or_mtoon;
                        double_sided = mat["doubleSided"].as_bool().unwrap_or(false);
                        metallic_factor = if is_unlit_or_mtoon { 0.0 } else { 1.0 };
                        roughness_factor = if is_unlit_or_mtoon { 0.52 } else { 1.0 };

                        let pbr = &mat["pbrMetallicRoughness"];
                        if let Some(arr) = pbr["baseColorFactor"].as_array() {
                            if arr.len() == 4 {
                                base_color = [
                                    arr[0].as_f64().unwrap_or(1.0) as f32,
                                    arr[1].as_f64().unwrap_or(1.0) as f32,
                                    arr[2].as_f64().unwrap_or(1.0) as f32,
                                    arr[3].as_f64().unwrap_or(1.0) as f32,
                                ];
                            }
                        }
                        if let Some(mf) = pbr["metallicFactor"].as_f64() {
                            metallic_factor = (mf as f32).clamp(0.0, 1.0);
                        }
                        if let Some(rf) = pbr["roughnessFactor"].as_f64() {
                            roughness_factor = (rf as f32).clamp(0.04, 1.0);
                        }
                        tex_idx = resolve_tex_idx(&pbr["baseColorTexture"]);
                        if let Some(xform) = pbr["baseColorTexture"]["extensions"]
                            ["KHR_texture_transform"]
                            .as_object()
                        {
                            if let Some(sc) = xform.get("scale").and_then(|v| v.as_array()) {
                                if sc.len() == 2 {
                                    uv_scale = Vec2::new(
                                        sc[0].as_f64().unwrap_or(1.0) as f32,
                                        sc[1].as_f64().unwrap_or(1.0) as f32,
                                    );
                                }
                            }
                            if let Some(off) = xform.get("offset").and_then(|v| v.as_array()) {
                                if off.len() == 2 {
                                    uv_offset = Vec2::new(
                                        off[0].as_f64().unwrap_or(0.0) as f32,
                                        off[1].as_f64().unwrap_or(0.0) as f32,
                                    );
                                }
                            }
                        }
                        mr_texture_idx = resolve_tex_idx(&pbr["metallicRoughnessTexture"]);

                        let em_strength = exts["KHR_materials_emissive_strength"]
                            ["emissiveStrength"]
                            .as_f64()
                            .unwrap_or(1.0)
                            .clamp(0.0, 4.0) as f32;
                        if let Some(arr) = mat["emissiveFactor"].as_array() {
                            if arr.len() == 3 {
                                emissive_factor = [
                                    (arr[0].as_f64().unwrap_or(0.0) as f32) * em_strength,
                                    (arr[1].as_f64().unwrap_or(0.0) as f32) * em_strength,
                                    (arr[2].as_f64().unwrap_or(0.0) as f32) * em_strength,
                                ];
                            }
                        }
                        emissive_texture_idx = resolve_tex_idx(&mat["emissiveTexture"]);

                        match mat["alphaMode"].as_str().unwrap_or("OPAQUE") {
                            "MASK" => alpha_mode = AlphaMode::Mask,
                            "BLEND" => alpha_mode = AlphaMode::Blend,
                            _ => alpha_mode = AlphaMode::Opaque,
                        }
                        alpha_cutoff = mat["alphaCutoff"].as_f64().unwrap_or(0.5) as f32;

                        let transmission = exts["KHR_materials_transmission"]["transmissionFactor"]
                            .as_f64()
                            .unwrap_or(0.0) as f32;
                        is_glass = transmission > 0.25
                            || (alpha_mode == AlphaMode::Blend
                                && base_color[3] < 0.65
                                && roughness_factor <= 0.15);
                    }
                }

                let mut bmin = Vec3::splat(f32::INFINITY);
                let mut bmax = Vec3::splat(f32::NEG_INFINITY);
                let mut centroid = Vec3::ZERO;
                let mut v_cnt_used = 0u32;
                for &vi in &indices {
                    if let Some(&vp) = pos.get(vi) {
                        bmin = bmin.min(vp);
                        bmax = bmax.max(vp);
                        centroid += vp;
                        v_cnt_used += 1;
                    }
                }
                let mut signed_vol6 = 0.0f64;
                let mut out_dot = 0.0f64;
                if v_cnt_used > 0 {
                    centroid /= v_cnt_used as f32;
                    for tri in indices.as_chunks::<3>().0.iter().copied() {
                        let (i0, i1, i2) = (tri[0], tri[1], tri[2]);
                        if i0 >= pos.len() || i1 >= pos.len() || i2 >= pos.len() {
                            continue;
                        }
                        let a = pos[i0] - centroid;
                        let b = pos[i1] - centroid;
                        let c = pos[i2] - centroid;
                        signed_vol6 += a.dot(b.cross(c)) as f64;
                        let fnrm = (b - a).cross(c - a);
                        let mid = (a + b + c) * (1.0 / 3.0);
                        out_dot += fnrm.dot(mid) as f64;
                    }
                }
                let base_luma =
                    0.2126 * base_color[0] + 0.7152 * base_color[1] + 0.0722 * base_color[2];
                let is_outline_candidate = !double_sided
                    && tex_idx.is_none()
                    && base_luma < 0.22
                    && indices.len() >= 12
                    && signed_vol6 < -1e-4
                    && out_dot < -1e-4;

                let mut local_tris = Vec::with_capacity(indices.len() / 3);
                for (tri_idx, tri) in indices.as_chunks::<3>().0.iter().copied().enumerate() {
                    let (i0, i1, i2) = (tri[0], tri[1], tri[2]);
                    if i0 >= pos.len() || i1 >= pos.len() || i2 >= pos.len() {
                        continue;
                    }
                    let (p0, p1, p2) = (pos[i0], pos[i1], pos[i2]);
                    let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Y);
                    local_tris.push(SkinnedBakedTriangle {
                        tri: BakedTriangle {
                            pos: [p0, p1, p2],
                            norm: [
                                norm.get(i0).copied().unwrap_or(face_n),
                                norm.get(i1).copied().unwrap_or(face_n),
                                norm.get(i2).copied().unwrap_or(face_n),
                            ],
                            uv: [
                                uv.get(i0).copied().unwrap_or(Vec2::ZERO),
                                uv.get(i1).copied().unwrap_or(Vec2::ZERO),
                                uv.get(i2).copied().unwrap_or(Vec2::ZERO),
                            ],
                            color: [
                                color_attr.get(i0).copied().unwrap_or([1.0; 4]),
                                color_attr.get(i1).copied().unwrap_or([1.0; 4]),
                                color_attr.get(i2).copied().unwrap_or([1.0; 4]),
                            ],
                            base_color,
                            texture_idx: tex_idx,
                            metallic_factor,
                            roughness_factor,
                            mr_texture_idx,
                            emissive_factor,
                            emissive_texture_idx,
                            uv_scale,
                            uv_offset,
                            alpha_mode,
                            alpha_cutoff,
                            is_glass,
                            double_sided,
                            is_unlit,
                            provenance: Some(TriangleProvenance {
                                node_idx: usize::MAX,
                                mesh_idx,
                                primitive_idx: prim_idx,
                                triangle_idx: tri_idx,
                                vertex_indices: [i0, i1, i2],
                            }),
                        },
                        joints: [
                            joints_attr.get(i0).copied().unwrap_or([0; 4]),
                            joints_attr.get(i1).copied().unwrap_or([0; 4]),
                            joints_attr.get(i2).copied().unwrap_or([0; 4]),
                        ],
                        weights: [
                            weights_attr.get(i0).copied().unwrap_or([0.0; 4]),
                            weights_attr.get(i1).copied().unwrap_or([0.0; 4]),
                            weights_attr.get(i2).copied().unwrap_or([0.0; 4]),
                        ],
                    });
                }
                all_prim_candidates.push(PrimCandidate {
                    mesh_idx,
                    v_cnt: pos.len(),
                    i_cnt: indices.len(),
                    bmin,
                    bmax,
                    signed_vol6,
                    out_dot,
                    is_outline_candidate,
                    tris: local_tris,
                });
            }
        }
    }

    // Only strip inverted-hull outline shells that are dark, untextured, single-sided, negative-volume
    // copies of a co-located positive-volume twin primitive in the same GLB.
    let positive_sigs: Vec<(usize, usize, Vec3, Vec3)> = all_prim_candidates
        .iter()
        .filter(|c| c.signed_vol6 > 1e-4 && c.out_dot > 1e-4)
        .map(|c| (c.v_cnt, c.i_cnt, c.bmin, c.bmax))
        .collect();
    for cand in all_prim_candidates {
        let is_inverted_hull_copy = cand.is_outline_candidate
            && positive_sigs.iter().any(|&(pv, pi, pbmin, pbmax)| {
                if pv != cand.v_cnt || pi != cand.i_cnt {
                    return false;
                }
                let diag = (pbmax - pbmin).length().max(1e-4);
                (pbmin - cand.bmin).length() <= diag * 0.05
                    && (pbmax - cand.bmax).length() <= diag * 0.05
            });
        if !is_inverted_hull_copy {
            mesh_prims[cand.mesh_idx].extend(cand.tris);
        }
    }

    let mut triangles = Vec::new();
    let mut skinned_tris = Vec::new();
    let mut parsed_joints: Vec<GlbJointSpec> = Vec::new();
    let mut anim_adjusts: HashMap<usize, JointAnimAdjust> = HashMap::new();
    let mut joint_node_set: HashSet<usize> = HashSet::new();

    if let Some(nodes) = doc["nodes"].as_array().filter(|n| !n.is_empty()) {
        let mut node_parents = vec![None; nodes.len()];
        for (ni, n) in nodes.iter().enumerate() {
            if let Some(children) = n["children"].as_array() {
                for ch in children {
                    if let Some(ci) = ch.as_u64().map(|v| v as usize) {
                        if ci < node_parents.len() {
                            node_parents[ci] = Some(ni);
                        }
                    }
                }
            }
        }

        let mut stack: Vec<(usize, Mat4)> = Vec::new();
        let active_scene = doc["scene"].as_u64().unwrap_or(0) as usize;
        let roots = doc["scenes"]
            .as_array()
            .and_then(|s| s.get(active_scene))
            .and_then(|sc| sc["nodes"].as_array());
        if let Some(roots) = roots {
            for r in roots {
                if let Some(ni) = r.as_u64().map(|v| v as usize) {
                    if ni < nodes.len() {
                        stack.push((ni, Mat4::IDENTITY));
                    }
                }
            }
        } else {
            for (ni, p) in node_parents.iter().enumerate() {
                if p.is_none() {
                    stack.push((ni, Mat4::IDENTITY));
                }
            }
        }

        let mut node_worlds = vec![Mat4::IDENTITY; nodes.len()];
        let mut visited = vec![false; nodes.len()];
        while let Some((ni, parent_m)) = stack.pop() {
            if ni >= nodes.len() || visited[ni] {
                continue;
            }
            visited[ni] = true;
            let wm = parent_m * parse_node_local_mat(&nodes[ni]);
            node_worlds[ni] = wm;
            if let Some(children) = nodes[ni]["children"].as_array() {
                for ch in children {
                    if let Some(ci) = ch.as_u64().map(|v| v as usize) {
                        if ci < nodes.len() {
                            stack.push((ci, wm));
                        }
                    }
                }
            }
        }

        struct ParsedSkin {
            joint_nodes: Vec<usize>,
            ibms: Vec<Mat4>,
        }
        enum MeshBinding {
            Skinned {
                node_idx: usize,
                mesh_idx: usize,
                skin_idx: usize,
            },
            Rigid {
                node_idx: usize,
                mesh_idx: usize,
            },
        }

        let skins_arr = doc["skins"].as_array();
        let mut parsed_skins: HashMap<usize, ParsedSkin> = HashMap::new();
        let mut skin_visit_order: Vec<usize> = Vec::new();
        let mut mesh_bindings: Vec<MeshBinding> = Vec::new();
        let mut has_skinned_mesh = false;
        // Playback falls back to every root when a scene omits its nodes.
        // A declared empty or invalid scene grants no static-copy selections.
        let mut inventory = metadata.as_deref_mut().filter(|_| {
            roots.is_some() || (doc.get("scenes").is_none() && doc.get("scene").is_none())
        });
        let capture_inventory = inventory.is_some();

        for (ni, node) in nodes.iter().enumerate() {
            if !visited[ni] {
                continue;
            }
            let Some(mi) = node["mesh"].as_u64().map(|v| v as usize) else {
                continue;
            };
            let start = triangles.len();
            let mut record = |out: &mut Vec<BakedTriangle>, mirrored, problem| {
                if let Some(data) = inventory.as_deref_mut() {
                    let problem = incomplete_attributes
                        .get(&mi)
                        .map(String::as_str)
                        .or(problem);
                    data.inventory
                        .record_node(&doc, ni, mi, &mut out[start..], mirrored, problem);
                }
            };
            let Some(local_tris) = mesh_prims.get(mi) else {
                record(&mut triangles, false, Some("missing mesh"));
                continue;
            };
            if let Some(si) = node["skin"].as_u64().map(|v| v as usize) {
                if let Some(skin) = skins_arr.and_then(|s| s.get(si)) {
                    let parsed = parsed_skins.entry(si).or_insert_with(|| {
                        let ibms = skin["inverseBindMatrices"]
                            .as_u64()
                            .map(|a| reader.read_mat4_vec(a as usize))
                            .unwrap_or_default();
                        let joint_nodes: Vec<usize> = skin["joints"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .map(|jv| jv.as_u64().unwrap_or(0) as usize)
                                    .collect()
                            })
                            .unwrap_or_default();
                        if !joint_nodes.is_empty() {
                            skin_visit_order.push(si);
                        }
                        ParsedSkin { joint_nodes, ibms }
                    });
                    if !parsed.joint_nodes.is_empty() {
                        let joint_mats: Vec<Mat4> = parsed
                            .joint_nodes
                            .iter()
                            .enumerate()
                            .map(|(ji, &j_node)| {
                                let j_world =
                                    node_worlds.get(j_node).copied().unwrap_or(Mat4::IDENTITY);
                                let ibm = parsed.ibms.get(ji).copied().unwrap_or(Mat4::IDENTITY);
                                j_world * ibm
                            })
                            .collect();
                        push_skinned(&mut triangles, local_tris, &joint_mats);
                        if capture_inventory {
                            let problem = static_pose::prepare_skin(
                                &doc,
                                skin,
                                parsed.ibms.len(),
                                &visited,
                                local_tris,
                                &mut triangles[start..],
                                &joint_mats,
                            )
                            .err();
                            record(&mut triangles, false, problem);
                        }
                        has_skinned_mesh = true;
                        mesh_bindings.push(MeshBinding::Skinned {
                            node_idx: ni,
                            mesh_idx: mi,
                            skin_idx: si,
                        });
                        continue;
                    }
                }
            }
            let normal = if capture_inventory {
                static_pose::normal_matrix(node_worlds[ni]).map(|(matrix, _)| matrix)
            } else {
                None
            };
            let mirrored = push_transformed(&mut triangles, local_tris, node_worlds[ni], normal);
            let problem = if node.get("skin").is_some() {
                Some("missing skin or joints")
            } else if normal.is_none() {
                Some("singular node transform")
            } else {
                None
            };
            record(&mut triangles, mirrored, problem);
            mesh_bindings.push(MeshBinding::Rigid {
                node_idx: ni,
                mesh_idx: mi,
            });
        }

        // Collect all visited nodes driven by TRS animation channels (plus which nodes animate scale
        // so scale-zero visibility-toggled expression swaps & held props are preserved).
        let mut animated_trs_nodes: Vec<usize> = Vec::new();
        let mut animated_trs_seen: HashSet<usize> = HashSet::new();
        let mut animated_scale_nodes: HashSet<usize> = HashSet::new();
        if let Some(anims) = doc["animations"].as_array() {
            for anim in anims {
                if let Some(chs) = anim["channels"].as_array() {
                    for ch in chs {
                        let path = ch["target"]["path"].as_str().unwrap_or("");
                        if matches!(path, "translation" | "rotation" | "scale") {
                            if let Some(tn) = ch["target"]["node"].as_u64().map(|v| v as usize) {
                                if tn < nodes.len() && visited[tn] {
                                    if animated_trs_seen.insert(tn) {
                                        animated_trs_nodes.push(tn);
                                    }
                                    if path == "scale" {
                                        animated_scale_nodes.insert(tn);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let has_animated_scale_in_chain = |mut ni: usize| -> bool {
            let mut guard = 0usize;
            while guard <= nodes.len() {
                if animated_scale_nodes.contains(&ni) {
                    return true;
                }
                let Some(p) = node_parents.get(ni).copied().flatten() else {
                    break;
                };
                ni = p;
                guard += 1;
            }
            false
        };

        if has_skinned_mesh || !animated_trs_nodes.is_empty() {
            let mut unified_joint_nodes: Vec<usize> = Vec::new();
            let mut unified_ibms: Vec<Mat4> = Vec::new();
            let mut node_to_unified: HashMap<usize, usize> = HashMap::new();
            let mut skin_align_mats: HashMap<usize, Mat4> = HashMap::new();

            // 1. Merge ALL referenced skins into the unified joint table, aligning mesh-space
            //    frames if two skins bind a shared joint with different IBMs.
            for &si in &skin_visit_order {
                let ps = &parsed_skins[&si];
                let mut align_mat = Mat4::IDENTITY;
                let mut align_inv = Mat4::IDENTITY;
                for (ji, &jn) in ps.joint_nodes.iter().enumerate() {
                    if let Some(&u_idx) = node_to_unified.get(&jn) {
                        let existing_ibm = unified_ibms[u_idx];
                        let this_ibm = ps.ibms.get(ji).copied().unwrap_or(Mat4::IDENTITY);
                        if !existing_ibm.abs_diff_eq(this_ibm, 1e-4)
                            && existing_ibm.determinant().abs() > 1e-12
                        {
                            let cand = existing_ibm.inverse() * this_ibm;
                            if cand.determinant().abs() > 1e-12 {
                                align_mat = cand;
                                align_inv = cand.inverse();
                            }
                        }
                        break;
                    }
                }
                skin_align_mats.insert(si, align_mat);
                for (ji, &jn) in ps.joint_nodes.iter().enumerate() {
                    if jn >= nodes.len() {
                        continue;
                    }
                    node_to_unified.entry(jn).or_insert_with(|| {
                        let u_idx = unified_joint_nodes.len();
                        let this_ibm = ps.ibms.get(ji).copied().unwrap_or(Mat4::IDENTITY);
                        unified_joint_nodes.push(jn);
                        unified_ibms.push(this_ibm * align_inv);
                        u_idx
                    });
                }
            }

            // 2. Include all visited animated TRS nodes not already present in a skin.
            for &ni in &animated_trs_nodes {
                node_to_unified.entry(ni).or_insert_with(|| {
                    let u_idx = unified_joint_nodes.len();
                    unified_joint_nodes.push(ni);
                    unified_ibms.push(Mat4::IDENTITY);
                    u_idx
                });
            }

            // 3. Include all visited non-skinned rigid mesh nodes (keeping scale-zero nodes that
            //    are scale-animated in clips, e.g. expression swaps & held props).
            for binding in &mesh_bindings {
                let MeshBinding::Rigid { node_idx: ni, .. } = *binding else {
                    continue;
                };
                if node_worlds[ni].determinant().abs() <= 1e-10 && !has_animated_scale_in_chain(ni)
                {
                    continue;
                }
                node_to_unified.entry(ni).or_insert_with(|| {
                    let u_idx = unified_joint_nodes.len();
                    unified_joint_nodes.push(ni);
                    unified_ibms.push(Mat4::IDENTITY);
                    u_idx
                });
            }

            let (sorted, orig_to_sorted, adjusts) =
                build_topological_joints(nodes, &node_parents, &unified_joint_nodes, &unified_ibms);
            joint_node_set = sorted.iter().map(|j| j.node_idx).collect();
            parsed_joints = sorted;
            anim_adjusts = adjusts;

            // Precompute per-skin joint index remaps into the sorted unified table.
            let mut skin_remaps: HashMap<usize, Vec<u16>> = HashMap::new();
            for &si in &skin_visit_order {
                let ps = &parsed_skins[&si];
                let remap: Vec<u16> = ps
                    .joint_nodes
                    .iter()
                    .map(|jn| {
                        node_to_unified
                            .get(jn)
                            .and_then(|&u| orig_to_sorted.get(u).copied())
                            .unwrap_or(0)
                    })
                    .collect();
                skin_remaps.insert(si, remap);
            }

            // Emit all skinned and rigid mesh triangles in scene-node order matching `base_mesh`.
            for binding in &mesh_bindings {
                match *binding {
                    MeshBinding::Skinned {
                        node_idx,
                        mesh_idx,
                        skin_idx,
                    } => {
                        let local_tris = &mesh_prims[mesh_idx];
                        let remap = &skin_remaps[&skin_idx];
                        let pre_m = skin_align_mats
                            .get(&skin_idx)
                            .copied()
                            .unwrap_or(Mat4::IDENTITY);
                        push_voxlet_skinned_tris(
                            &mut skinned_tris,
                            local_tris,
                            pre_m,
                            Some(remap),
                            None,
                            node_idx,
                        );
                    }
                    MeshBinding::Rigid { node_idx, mesh_idx } => {
                        if node_worlds[node_idx].determinant().abs() <= 1e-10
                            && !has_animated_scale_in_chain(node_idx)
                        {
                            continue;
                        }
                        let Some(&u_idx) = node_to_unified.get(&node_idx) else {
                            continue;
                        };
                        let sorted_j = orig_to_sorted[u_idx];
                        let existing_ibm = unified_ibms[u_idx];
                        // If this node was also a skin joint with a non-identity IBM, pre-invert
                        // it so `W_node(t) * IBM_node * (IBM_node^-1 * p_local) == W_node(t) * p_local`.
                        let pre_m = if !existing_ibm.abs_diff_eq(Mat4::IDENTITY, 1e-5)
                            && existing_ibm.determinant().abs() > 1e-10
                        {
                            existing_ibm.inverse()
                        } else {
                            Mat4::IDENTITY
                        };
                        let local_tris = &mesh_prims[mesh_idx];
                        push_voxlet_skinned_tris(
                            &mut skinned_tris,
                            local_tris,
                            pre_m,
                            None,
                            Some(sorted_j),
                            node_idx,
                        );
                    }
                }
            }
        }
    } else {
        for local_tris in &mesh_prims {
            push_transformed(&mut triangles, local_tris, Mat4::IDENTITY, None);
        }
    }

    let (animations, unsupported_channels) =
        parse_animations(&doc, &reader, &joint_node_set, &anim_adjusts);
    let source_content_id = format!("{:016x}", voxlet_format::fnv1a_64(bytes));

    if let Some(data) = metadata {
        data.inventory.describe(&doc, &source_content_id);
    }
    Ok(LoadedAnimatedGlb {
        base_mesh: LoadedMesh {
            triangles,
            textures,
        },
        skinned_tris,
        joints: parsed_joints,
        animations,
        source_content_id,
        unsupported_channels,
    })
}

/// Parses a glTF 2.0 binary `.glb` buffer (supports `POSITION`, `NORMAL`, `TEXCOORD_0`, indices,
/// `baseColorFactor`, and embedded PNG/JPEG `baseColorTexture`).
pub fn load_glb_bytes(bytes: &[u8], label: &str) -> Result<LoadedMesh, CompileError> {
    load_animated_glb_bytes(bytes, label).map(|g| g.base_mesh)
}

/// Loads either a `.obj` or `.glb` file by extension / magic bytes.
pub fn load_mesh_file(path: &Path) -> Result<LoadedMesh, CompileError> {
    let bytes = fs::read(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    if bytes.starts_with(b"glTF") {
        load_glb_bytes(&bytes, &path.display().to_string())
    } else {
        load_obj_mesh(path)
    }
}

/// Loads an animated `.glb` / `.vrm` file, falling back cleanly to static `LoadedMesh` with
/// empty `joints`/`animations` for `.obj` or unrigged `.glb`.
pub fn load_animated_glb_file(path: &Path) -> Result<LoadedAnimatedGlb, CompileError> {
    parse_animated_file(path, None)
}

pub(super) fn parse_animated_file(
    path: &Path,
    metadata: Option<&mut AuthoringMetadata>,
) -> Result<LoadedAnimatedGlb, CompileError> {
    let bytes = fs::read(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    if bytes.starts_with(b"glTF") {
        parse_animated_glb(&bytes, &path.display().to_string(), metadata)
    } else {
        let base_mesh = load_obj_mesh(path)?;
        let source_content_id = format!("{:016x}", voxlet_format::fnv1a_64(&bytes));
        if let Some(data) = metadata {
            data.inventory
                .source_content_id
                .clone_from(&source_content_id);
        }
        Ok(LoadedAnimatedGlb {
            base_mesh,
            skinned_tris: Vec::new(),
            joints: Vec::new(),
            animations: Vec::new(),
            source_content_id,
            unsupported_channels: Vec::new(),
        })
    }
}
