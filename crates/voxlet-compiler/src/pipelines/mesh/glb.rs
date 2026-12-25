use std::collections::HashMap;
use std::fs;
use std::path::Path;

use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use image::RgbaImage;
use serde_json::Value;

use super::obj::load_obj_mesh;
use super::types::{AlphaMode, BakedTriangle, LoadedMesh};
use crate::importers::ImportError;
use crate::pack::CompileError;

/// Parses a glTF 2.0 binary `.glb` buffer (supports `POSITION`, `NORMAL`, `TEXCOORD_0`, indices,
/// `baseColorFactor`, and embedded PNG/JPEG `baseColorTexture`).
pub fn load_glb_bytes(bytes: &[u8], label: &str) -> Result<LoadedMesh, CompileError> {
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

    let buffer_views = doc["bufferViews"].as_array();
    let accessors = doc["accessors"].as_array();

    let view_slice = |bv_idx: usize| -> Option<&[u8]> {
        let bv = buffer_views?.get(bv_idx)?;
        let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = bv["byteLength"].as_u64()? as usize;
        bin_slice.get(off..off + len)
    };

    let read_f32_vec3 = |acc_idx: usize| -> Vec<Vec3> {
        let Some(acc) = accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let Some(bv_idx) = acc["bufferView"].as_u64().map(|v| v as usize) else {
            return Vec::new();
        };
        let Some(raw) = view_slice(bv_idx) else {
            return Vec::new();
        };
        let base_off = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let stride = buffer_views
            .and_then(|bvs| bvs.get(bv_idx))
            .and_then(|bv| bv["byteStride"].as_u64())
            .map(|s| s as usize)
            .unwrap_or(12);
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = base_off + i * stride;
            if o + 12 > raw.len() {
                break;
            }
            let x = f32::from_le_bytes(raw[o..o + 4].try_into().unwrap());
            let y = f32::from_le_bytes(raw[o + 4..o + 8].try_into().unwrap());
            let z = f32::from_le_bytes(raw[o + 8..o + 12].try_into().unwrap());
            out.push(Vec3::new(x, y, z)); // keep raw glTF Y-up until node world transform is applied
        }
        out
    };

    let read_f32_vec2 = |acc_idx: usize| -> Vec<Vec2> {
        let Some(acc) = accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let Some(bv_idx) = acc["bufferView"].as_u64().map(|v| v as usize) else {
            return Vec::new();
        };
        let Some(raw) = view_slice(bv_idx) else {
            return Vec::new();
        };
        let base_off = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let stride = buffer_views
            .and_then(|bvs| bvs.get(bv_idx))
            .and_then(|bv| bv["byteStride"].as_u64())
            .map(|s| s as usize)
            .unwrap_or(8);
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
    };

    let read_indices = |acc_idx: usize| -> Vec<usize> {
        let Some(acc) = accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let Some(bv_idx) = acc["bufferView"].as_u64().map(|v| v as usize) else {
            return Vec::new();
        };
        let Some(raw) = view_slice(bv_idx) else {
            return Vec::new();
        };
        let base_off = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let comp = acc["componentType"].as_u64().unwrap_or(5123);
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
    };

    let read_mat4_vec = |acc_idx: usize| -> Vec<Mat4> {
        let Some(acc) = accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let Some(bv_idx) = acc["bufferView"].as_u64().map(|v| v as usize) else {
            return Vec::new();
        };
        let Some(raw) = view_slice(bv_idx) else {
            return Vec::new();
        };
        let base_off = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let stride = buffer_views
            .and_then(|bvs| bvs.get(bv_idx))
            .and_then(|bv| bv["byteStride"].as_u64())
            .map(|s| s as usize)
            .unwrap_or(64);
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
    };

    let read_u16_vec4 = |acc_idx: usize| -> Vec<[u16; 4]> {
        let Some(acc) = accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let Some(bv_idx) = acc["bufferView"].as_u64().map(|v| v as usize) else {
            return Vec::new();
        };
        let Some(raw) = view_slice(bv_idx) else {
            return Vec::new();
        };
        let base_off = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let comp = acc["componentType"].as_u64().unwrap_or(5121);
        let default_stride = if comp == 5123 { 8 } else { 4 };
        let stride = buffer_views
            .and_then(|bvs| bvs.get(bv_idx))
            .and_then(|bv| bv["byteStride"].as_u64())
            .map(|s| s as usize)
            .unwrap_or(default_stride);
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
    };

    let read_f32_vec4 = |acc_idx: usize| -> Vec<[f32; 4]> {
        let Some(acc) = accessors.and_then(|a| a.get(acc_idx)) else {
            return Vec::new();
        };
        let Some(bv_idx) = acc["bufferView"].as_u64().map(|v| v as usize) else {
            return Vec::new();
        };
        let Some(raw) = view_slice(bv_idx) else {
            return Vec::new();
        };
        let base_off = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let comp = acc["componentType"].as_u64().unwrap_or(5126);
        let default_stride = match comp {
            5121 => 4,
            5123 => 8,
            _ => 16,
        };
        let stride = buffer_views
            .and_then(|bvs| bvs.get(bv_idx))
            .and_then(|bv| bv["byteStride"].as_u64())
            .map(|s| s as usize)
            .unwrap_or(default_stride);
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
    };

    let mut textures: Vec<RgbaImage> = Vec::new();
    let mut image_to_tex_idx: HashMap<usize, usize> = HashMap::new();
    if let Some(images) = doc["images"].as_array() {
        for (ii, im) in images.iter().enumerate() {
            if let Some(bv) = im["bufferView"].as_u64().map(|v| v as usize) {
                if let Some(raw) = view_slice(bv) {
                    if let Ok(decoded) = image::load_from_memory(raw) {
                        let ti = textures.len();
                        textures.push(decoded.to_rgba8());
                        image_to_tex_idx.insert(ii, ti);
                    }
                }
            }
        }
    }

    struct SkinnedTri {
        tri: BakedTriangle,
        joints: [[u16; 4]; 3],
        weights: [[f32; 4]; 3],
    }

    let mut mesh_prims: Vec<Vec<SkinnedTri>> = Vec::new();
    if let Some(meshes) = doc["meshes"].as_array() {
        mesh_prims.reserve(meshes.len());
        for mesh in meshes {
            let mut local_tris = Vec::new();
            let Some(prims) = mesh["primitives"].as_array() else {
                mesh_prims.push(local_tris);
                continue;
            };
            for prim in prims {
                let Some(pos_acc) = prim["attributes"]["POSITION"].as_u64().map(|v| v as usize)
                else {
                    continue;
                };
                let pos = read_f32_vec3(pos_acc);
                let norm = prim["attributes"]["NORMAL"]
                    .as_u64()
                    .map(|v| read_f32_vec3(v as usize))
                    .unwrap_or_default();
                let uv = prim["attributes"]["TEXCOORD_0"]
                    .as_u64()
                    .map(|v| read_f32_vec2(v as usize))
                    .unwrap_or_default();
                let joints_attr = prim["attributes"]["JOINTS_0"]
                    .as_u64()
                    .map(|v| read_u16_vec4(v as usize))
                    .unwrap_or_default();
                let weights_attr = prim["attributes"]["WEIGHTS_0"]
                    .as_u64()
                    .map(|v| read_f32_vec4(v as usize))
                    .unwrap_or_default();
                let indices: Vec<usize> = prim["indices"]
                    .as_u64()
                    .map(|v| read_indices(v as usize))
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
                        let exts = &mat["extensions"];
                        let is_unlit_or_mtoon = exts["KHR_materials_unlit"].is_object()
                            || exts["VRMC_materials_mtoon"].is_object();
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
                        if let Some(xform) =
                            pbr["baseColorTexture"]["extensions"]["KHR_texture_transform"].as_object()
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

                for tri in indices.as_chunks::<3>().0 {
                    let (i0, i1, i2) = (tri[0], tri[1], tri[2]);
                    if i0 >= pos.len() || i1 >= pos.len() || i2 >= pos.len() {
                        continue;
                    }
                    let (p0, p1, p2) = (pos[i0], pos[i1], pos[i2]);
                    let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Y);
                    local_tris.push(SkinnedTri {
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
            }
            mesh_prims.push(local_tris);
        }
    }

    let gltf_to_voxlet = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
    let push_transformed =
        |out: &mut Vec<BakedTriangle>, local_tris: &[SkinnedTri], wm: Mat4| {
            let upper = Mat3::from_mat4(wm);
            let det = upper.determinant();
            let nmat = if det.abs() > 1e-6 {
                upper.inverse().transpose()
            } else {
                Mat3::IDENTITY
            };
            for st in local_tris {
                let tri = &st.tri;
                let p0 = gltf_to_voxlet(wm.transform_point3(tri.pos[0]));
                let p1 = gltf_to_voxlet(wm.transform_point3(tri.pos[1]));
                let p2 = gltf_to_voxlet(wm.transform_point3(tri.pos[2]));
                let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Z);
                let n0 = gltf_to_voxlet(nmat * tri.norm[0]).normalize_or(face_n);
                let n1 = gltf_to_voxlet(nmat * tri.norm[1]).normalize_or(face_n);
                let n2 = gltf_to_voxlet(nmat * tri.norm[2]).normalize_or(face_n);
                out.push(BakedTriangle {
                    pos: [p0, p1, p2],
                    norm: [n0, n1, n2],
                    uv: tri.uv,
                    base_color: tri.base_color,
                    texture_idx: tri.texture_idx,
                    metallic_factor: tri.metallic_factor,
                    roughness_factor: tri.roughness_factor,
                    mr_texture_idx: tri.mr_texture_idx,
                    emissive_factor: tri.emissive_factor,
                    emissive_texture_idx: tri.emissive_texture_idx,
                    uv_scale: tri.uv_scale,
                    uv_offset: tri.uv_offset,
                    alpha_mode: tri.alpha_mode,
                    alpha_cutoff: tri.alpha_cutoff,
                    is_glass: tri.is_glass,
                });
            }
        };

    let push_skinned = |out: &mut Vec<BakedTriangle>,
                        local_tris: &[SkinnedTri],
                        joint_mats: &[Mat4]| {
        for st in local_tris {
            let tri = &st.tri;
            let mut wp = [Vec3::ZERO; 3];
            let mut wn = [Vec3::ZERO; 3];
            for k in 0..3 {
                let w = st.weights[k];
                let wsum = w[0] + w[1] + w[2] + w[3];
                if wsum <= 1e-5 {
                    wp[k] = gltf_to_voxlet(tri.pos[k]);
                    wn[k] = gltf_to_voxlet(tri.norm[k]);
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
                    wp[k] = gltf_to_voxlet(p_acc);
                    wn[k] = gltf_to_voxlet(n_acc);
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
                uv: tri.uv,
                base_color: tri.base_color,
                texture_idx: tri.texture_idx,
                metallic_factor: tri.metallic_factor,
                roughness_factor: tri.roughness_factor,
                mr_texture_idx: tri.mr_texture_idx,
                emissive_factor: tri.emissive_factor,
                emissive_texture_idx: tri.emissive_texture_idx,
                uv_scale: tri.uv_scale,
                uv_offset: tri.uv_offset,
                alpha_mode: tri.alpha_mode,
                alpha_cutoff: tri.alpha_cutoff,
                is_glass: tri.is_glass,
            });
        }
    };

    let mut triangles = Vec::new();
    if let Some(nodes) = doc["nodes"].as_array().filter(|n| !n.is_empty()) {
        let parse_local = |node: &Value| -> Mat4 {
            if let Some(arr) = node["matrix"].as_array().filter(|a| a.len() == 16) {
                let mut m = [0.0f32; 16];
                for (i, v) in arr.iter().enumerate() {
                    m[i] = v.as_f64().unwrap_or(0.0) as f32;
                }
                return Mat4::from_cols_array(&m);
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
            Mat4::from_scale_rotation_translation(s, r, t)
        };

        let mut stack: Vec<(usize, Mat4)> = Vec::new();
        let active_scene = doc["scene"].as_u64().unwrap_or(0) as usize;
        if let Some(roots) = doc["scenes"]
            .as_array()
            .and_then(|s| s.get(active_scene))
            .and_then(|sc| sc["nodes"].as_array())
        {
            for r in roots {
                if let Some(ni) = r.as_u64().map(|v| v as usize) {
                    if ni < nodes.len() {
                        stack.push((ni, Mat4::IDENTITY));
                    }
                }
            }
        } else {
            let mut has_parent = vec![false; nodes.len()];
            for n in nodes {
                if let Some(children) = n["children"].as_array() {
                    for ch in children {
                        if let Some(ci) = ch.as_u64().map(|v| v as usize) {
                            if ci < has_parent.len() {
                                has_parent[ci] = true;
                            }
                        }
                    }
                }
            }
            for (ni, p) in has_parent.iter().enumerate() {
                if !*p {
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
            let node = &nodes[ni];
            let wm = parent_m * parse_local(node);
            node_worlds[ni] = wm;
            if let Some(children) = node["children"].as_array() {
                for ch in children {
                    if let Some(ci) = ch.as_u64().map(|v| v as usize) {
                        if ci < nodes.len() {
                            stack.push((ci, wm));
                        }
                    }
                }
            }
        }

        let skins_arr = doc["skins"].as_array();
        for (ni, node) in nodes.iter().enumerate() {
            if !visited[ni] {
                continue;
            }
            let Some(mi) = node["mesh"].as_u64().map(|v| v as usize) else {
                continue;
            };
            let Some(local_tris) = mesh_prims.get(mi) else {
                continue;
            };
            if let Some(si) = node["skin"].as_u64().map(|v| v as usize) {
                if let Some(skin) = skins_arr.and_then(|s| s.get(si)) {
                    let ibms = skin["inverseBindMatrices"]
                        .as_u64()
                        .map(|a| read_mat4_vec(a as usize))
                        .unwrap_or_default();
                    let joints: Vec<Mat4> = skin["joints"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .enumerate()
                                .map(|(ji, jv)| {
                                    let j_node = jv.as_u64().unwrap_or(0) as usize;
                                    let j_world = node_worlds
                                        .get(j_node)
                                        .copied()
                                        .unwrap_or(Mat4::IDENTITY);
                                    let ibm = ibms.get(ji).copied().unwrap_or(Mat4::IDENTITY);
                                    j_world * ibm
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !joints.is_empty() {
                        push_skinned(&mut triangles, local_tris, &joints);
                        continue;
                    }
                }
            }
            push_transformed(&mut triangles, local_tris, node_worlds[ni]);
        }
    } else {
        for local_tris in &mesh_prims {
            push_transformed(&mut triangles, local_tris, Mat4::IDENTITY);
        }
    }

    Ok(LoadedMesh {
        triangles,
        textures,
    })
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

