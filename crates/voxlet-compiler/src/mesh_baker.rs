//! Modeling-Grade 3D Surface Voxel Baker (`.glb` / `.obj` -> `SparseSurfaceVolume`).
//!
//! Converts textured high-poly 3D outer meshes into compact 2-level `8×8×8` sparse micro-voxel
//! surface shells storing per-voxel true-color RGB8 and smooth octahedral-encoded vertex normals.
//! Empty interior & exterior `8³` macro cells consume zero GPU memory and are skipped in 1 DDA step.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use image::RgbaImage;
use serde_json::Value;
use voxlet_format::{
    encode_octahedral_normal, AssetPackMeta, BundleMetadata, CameraPreset, EnvironmentSpec,
    RigBoneSpec, RigTemplate, SceneActorSpec, SparseSurfaceVolume, SurfaceMode, VoxelBrickAsset,
    VoxelBrickFrame, VoxletAssetPack, SURFACE_BLOCK_WORDS, SURFACE_EMPTY_CELL,
};

use crate::importers::ImportError;
use crate::pack::{CompileError, PaletteManifestSpec, PaletteSlotEntry};
use crate::recipe::SceneRecipeSpec;

#[derive(Debug, Clone)]
pub struct BakedTriangle {
    pub pos: [Vec3; 3],
    pub norm: [Vec3; 3],
    pub uv: [Vec2; 3],
    pub base_color: [f32; 4],
    pub texture_idx: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct LoadedMesh {
    pub triangles: Vec<BakedTriangle>,
    pub textures: Vec<RgbaImage>,
}

#[derive(Debug, Clone)]
pub struct BakeMeshReport {
    pub brick_dims: [u16; 3],
    pub macro_grid_dims: [u16; 3],
    pub occupied_blocks: usize,
    pub total_blocks: usize,
    pub active_voxels: usize,
    pub occupancy_ratio: f32,
}

#[derive(Default)]
struct VoxelAccum {
    r: f32,
    g: f32,
    b: f32,
    nx: f32,
    ny: f32,
    nz: f32,
    count: f32,
}

fn sample_tex(tex: &RgbaImage, uv: Vec2) -> [f32; 3] {
    let w = tex.width().max(1) as f32;
    let h = tex.height().max(1) as f32;
    let u = uv.x.rem_euclid(1.0);
    let v = (1.0 - uv.y).rem_euclid(1.0);
    let x = (u * (w - 1.0)).round().clamp(0.0, w - 1.0) as u32;
    let y = (v * (h - 1.0)).round().clamp(0.0, h - 1.0) as u32;
    let p = tex.get_pixel(x, y);
    [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
}

/// Loads a Wavefront `.obj` mesh (plus optional `.mtl` diffuse color/texture map).
pub fn load_obj_mesh(path: &Path) -> Result<LoadedMesh, CompileError> {
    let text = fs::read_to_string(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));

    let mut positions: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();
    let mut triangles: Vec<BakedTriangle> = Vec::new();
    let mut textures: Vec<RgbaImage> = Vec::new();
    let mut mtl_colors: HashMap<String, ([f32; 4], Option<usize>)> = HashMap::new();
    let mut active_color = [0.85f32, 0.85, 0.88, 1.0];
    let mut active_tex: Option<usize> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(tag) = parts.next() else { continue };
        match tag {
            "mtllib" => {
                if let Some(mtl_name) = parts.next() {
                    let mtl_path = base_dir.join(mtl_name);
                    if let Ok(mtl_text) = fs::read_to_string(&mtl_path) {
                        let mut cur_name = String::new();
                        let mut cur_kd = [0.85f32, 0.85, 0.88, 1.0];
                        let mut cur_tex: Option<usize> = None;
                        for ml in mtl_text.lines() {
                            let mt = ml.trim();
                            let mut mp = mt.split_whitespace();
                            match mp.next() {
                                Some("newmtl") => {
                                    if !cur_name.is_empty() {
                                        mtl_colors.insert(cur_name.clone(), (cur_kd, cur_tex));
                                    }
                                    cur_name = mp.next().unwrap_or("").to_string();
                                    cur_kd = [0.85, 0.85, 0.88, 1.0];
                                    cur_tex = None;
                                }
                                Some("Kd") => {
                                    let r = mp.next().and_then(|v| v.parse().ok()).unwrap_or(0.85);
                                    let g = mp.next().and_then(|v| v.parse().ok()).unwrap_or(0.85);
                                    let b = mp.next().and_then(|v| v.parse().ok()).unwrap_or(0.88);
                                    cur_kd = [r, g, b, 1.0];
                                }
                                Some("map_Kd") => {
                                    if let Some(tname) = mp.next() {
                                        let tpath = base_dir.join(tname);
                                        if let Ok(tbytes) = fs::read(&tpath) {
                                            if let Ok(img) = image::load_from_memory(&tbytes) {
                                                let ti = textures.len();
                                                textures.push(img.to_rgba8());
                                                cur_tex = Some(ti);
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        if !cur_name.is_empty() {
                            mtl_colors.insert(cur_name, (cur_kd, cur_tex));
                        }
                    }
                }
            }
            "usemtl" => {
                if let Some(name) = parts.next() {
                    if let Some(&(col, tex)) = mtl_colors.get(name) {
                        active_color = col;
                        active_tex = tex;
                    }
                }
            }
            "v" => {
                let x: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let y: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let z: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                positions.push(Vec3::new(x, -z, y)); // Y-up OBJ -> Z-up Voxlet
            }
            "vn" => {
                let x: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let y: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1.0);
                let z: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                normals.push(Vec3::new(x, -z, y).normalize_or(Vec3::Z));
            }
            "vt" => {
                let u: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let v: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                uvs.push(Vec2::new(u, v));
            }
            "f" => {
                let verts: Vec<(usize, Option<usize>, Option<usize>)> = parts
                    .filter_map(|tok| {
                        let mut seg = tok.split('/');
                        let vi: i64 = seg.next()?.parse().ok()?;
                        let p_idx = if vi > 0 {
                            (vi - 1) as usize
                        } else {
                            positions.len().checked_sub((-vi) as usize)?
                        };
                        let t_idx = seg.next().and_then(|s| {
                            if s.is_empty() {
                                None
                            } else {
                                let ti: i64 = s.parse().ok()?;
                                if ti > 0 {
                                    Some((ti - 1) as usize)
                                } else {
                                    uvs.len().checked_sub((-ti) as usize)
                                }
                            }
                        });
                        let n_idx = seg.next().and_then(|s| {
                            if s.is_empty() {
                                None
                            } else {
                                let ni: i64 = s.parse().ok()?;
                                if ni > 0 {
                                    Some((ni - 1) as usize)
                                } else {
                                    normals.len().checked_sub((-ni) as usize)
                                }
                            }
                        });
                        Some((p_idx, t_idx, n_idx))
                    })
                    .collect();

                if verts.len() >= 3 {
                    for i in 1..(verts.len() - 1) {
                        let tri_v = [verts[0], verts[i], verts[i + 1]];
                        let p0 = positions.get(tri_v[0].0).copied().unwrap_or(Vec3::ZERO);
                        let p1 = positions.get(tri_v[1].0).copied().unwrap_or(Vec3::ZERO);
                        let p2 = positions.get(tri_v[2].0).copied().unwrap_or(Vec3::ZERO);
                        let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Z);
                        let n0 = tri_v[0].2.and_then(|k| normals.get(k).copied()).unwrap_or(face_n);
                        let n1 = tri_v[1].2.and_then(|k| normals.get(k).copied()).unwrap_or(face_n);
                        let n2 = tri_v[2].2.and_then(|k| normals.get(k).copied()).unwrap_or(face_n);
                        let u0 = tri_v[0].1.and_then(|k| uvs.get(k).copied()).unwrap_or(Vec2::ZERO);
                        let u1 = tri_v[1].1.and_then(|k| uvs.get(k).copied()).unwrap_or(Vec2::ZERO);
                        let u2 = tri_v[2].1.and_then(|k| uvs.get(k).copied()).unwrap_or(Vec2::ZERO);
                        triangles.push(BakedTriangle {
                            pos: [p0, p1, p2],
                            norm: [n0, n1, n2],
                            uv: [u0, u1, u2],
                            base_color: active_color,
                            texture_idx: active_tex,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    Ok(LoadedMesh {
        triangles,
        textures,
    })
}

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

    let mut mesh_prims: Vec<Vec<BakedTriangle>> = Vec::new();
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
                let indices: Vec<usize> = prim["indices"]
                    .as_u64()
                    .map(|v| read_indices(v as usize))
                    .unwrap_or_else(|| (0..pos.len()).collect());

                let mut base_color = [0.85f32, 0.85, 0.88, 1.0];
                let mut tex_idx: Option<usize> = None;
                if let Some(mi) = prim["material"].as_u64().map(|v| v as usize) {
                    if let Some(mat) = doc["materials"].as_array().and_then(|m| m.get(mi)) {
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
                        if let Some(ti) = pbr["baseColorTexture"]["index"].as_u64().map(|v| v as usize)
                        {
                            if let Some(src_i) = doc["textures"]
                                .as_array()
                                .and_then(|ts| ts.get(ti))
                                .and_then(|t| t["source"].as_u64())
                                .map(|v| v as usize)
                            {
                                tex_idx = image_to_tex_idx.get(&src_i).copied();
                            }
                        }
                    }
                }

                for tri in indices.as_chunks::<3>().0 {
                    let (i0, i1, i2) = (tri[0], tri[1], tri[2]);
                    if i0 >= pos.len() || i1 >= pos.len() || i2 >= pos.len() {
                        continue;
                    }
                    let (p0, p1, p2) = (pos[i0], pos[i1], pos[i2]);
                    let face_n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Y);
                    local_tris.push(BakedTriangle {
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
                    });
                }
            }
            mesh_prims.push(local_tris);
        }
    }

    let gltf_to_voxlet = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
    let push_transformed = |out: &mut Vec<BakedTriangle>, local_tris: &[BakedTriangle], wm: Mat4| {
        let upper = Mat3::from_mat4(wm);
        let det = upper.determinant();
        let nmat = if det.abs() > 1e-6 {
            upper.inverse().transpose()
        } else {
            Mat3::IDENTITY
        };
        for tri in local_tris {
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

        let mut visited = vec![false; nodes.len()];
        while let Some((ni, parent_m)) = stack.pop() {
            if ni >= nodes.len() || visited[ni] {
                continue;
            }
            visited[ni] = true;
            let node = &nodes[ni];
            let wm = parent_m * parse_local(node);
            if let Some(mi) = node["mesh"].as_u64().map(|v| v as usize) {
                if let Some(local_tris) = mesh_prims.get(mi) {
                    push_transformed(&mut triangles, local_tris, wm);
                }
            }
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

/// Rasterizes a loaded 3D mesh surface conservatively into a 2-level `8×8×8` `SparseSurfaceVolume`
/// preserving true-color RGB8 samples and smooth octahedral-encoded surface normals.
pub fn bake_mesh_to_sparse_brick(
    mesh: &LoadedMesh,
    brick_id: impl Into<String>,
    max_resolution: u16,
) -> (VoxelBrickAsset, BakeMeshReport) {
    let res = max_resolution.clamp(16, 256) as f32;
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for tri in &mesh.triangles {
        for p in tri.pos {
            bmin = bmin.min(p);
            bmax = bmax.max(p);
        }
    }
    if !bmin.x.is_finite() {
        bmin = Vec3::ZERO;
        bmax = Vec3::ONE;
    }

    let extent = (bmax - bmin).max(Vec3::splat(1e-4));
    let max_ext = extent.max_element();
    let scale = (res - 2.0) / max_ext;

    let dims_x = ((extent.x * scale).ceil() as u16).saturating_add(2).clamp(8, 256);
    let dims_y = ((extent.y * scale).ceil() as u16).saturating_add(2).clamp(8, 256);
    let dims_z = ((extent.z * scale).ceil() as u16).saturating_add(2).clamp(8, 256);

    let mut accum: HashMap<(u16, u16, u16), VoxelAccum> = HashMap::new();

    for tri in &mesh.triangles {
        let p0 = (tri.pos[0] - bmin) * scale + Vec3::splat(1.0);
        let p1 = (tri.pos[1] - bmin) * scale + Vec3::splat(1.0);
        let p2 = (tri.pos[2] - bmin) * scale + Vec3::splat(1.0);
        let e1 = p1.distance(p0);
        let e2 = p2.distance(p0);
        let e3 = p2.distance(p1);
        let max_edge = e1.max(e2).max(e3);
        let steps = (max_edge / 0.42).ceil().clamp(1.0, 256.0) as i32;
        let tex = tri.texture_idx.and_then(|ti| mesh.textures.get(ti));

        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let rem = steps - i;
            for j in 0..=rem {
                let v = j as f32 / steps as f32;
                let w = 1.0 - u - v;
                let p = p0 * w + p1 * u + p2 * v;
                let n = (tri.norm[0] * w + tri.norm[1] * u + tri.norm[2] * v)
                    .normalize_or(Vec3::Z);
                let uv = tri.uv[0] * w + tri.uv[1] * u + tri.uv[2] * v;
                let col = if let Some(t) = tex {
                    let tc = sample_tex(t, uv);
                    [
                        tc[0] * tri.base_color[0],
                        tc[1] * tri.base_color[1],
                        tc[2] * tri.base_color[2],
                    ]
                } else {
                    [tri.base_color[0], tri.base_color[1], tri.base_color[2]]
                };

                let vx = (p.x.floor() as i32).clamp(0, dims_x as i32 - 1) as u16;
                let vy = (p.y.floor() as i32).clamp(0, dims_y as i32 - 1) as u16;
                let vz = (p.z.floor() as i32).clamp(0, dims_z as i32 - 1) as u16;
                let entry = accum.entry((vx, vy, vz)).or_default();
                entry.r += col[0];
                entry.g += col[1];
                entry.b += col[2];
                entry.nx += n.x;
                entry.ny += n.y;
                entry.nz += n.z;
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

    for ((vx, vy, vz), a) in accum {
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
        let r = ((a.r * inv_c).clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = ((a.g * inv_c).clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = ((a.b * inv_c).clamp(0.0, 1.0) * 255.0).round() as u8;
        let rgba_u32 = u32::from_le_bytes([r, g, b, 255]);

        let oct = encode_octahedral_normal([a.nx, a.ny, a.nz]);
        let rough: u8 = 180;
        let emissive: u8 = 0;
        let norm_u32 = u32::from_le_bytes([oct[0], oct[1], rough, emissive]);

        blocks[blk_id as usize][w_off] = rgba_u32;
        blocks[blk_id as usize][w_off + 1] = norm_u32;
    }

    let sparse = SparseSurfaceVolume {
        grid_dims: [gx, gy, gz],
        macro_cells,
        blocks,
    };
    let report = BakeMeshReport {
        brick_dims: [dims_x, dims_y, dims_z],
        macro_grid_dims: [gx, gy, gz],
        occupied_blocks: sparse.blocks.len(),
        total_blocks,
        active_voxels,
        occupancy_ratio: sparse.occupancy_ratio(),
    };

    let brick = VoxelBrickAsset {
        id: brick_id.into(),
        dims: [dims_x, dims_y, dims_z],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "surface_0".into(),
            voxels: Vec::new(),
            sparse_surface: Some(sparse),
        }],
    };
    (brick, report)
}

/// Convenience helper baking a `.glb` / `.obj` directly into a binary `.vxpack` and optional showcase `.vxc` scene.
pub fn bake_mesh_file_to_outputs(
    mesh_path: &Path,
    out_pack_path: &Path,
    out_scene_path: Option<&Path>,
    id: &str,
    resolution: u16,
) -> Result<BakeMeshReport, CompileError> {
    let loaded = load_mesh_file(mesh_path)?;
    let (brick, report) = bake_mesh_to_sparse_brick(&loaded, id, resolution);
    let max_dim = brick.dims[0].max(brick.dims[1]).max(brick.dims[2]) as f32;
    let height_z = brick.dims[2] as f32;

    let pal = PaletteManifestSpec {
        name: format!("{id}-surface"),
        slots: vec![
            PaletteSlotEntry {
                index: 1,
                name: "base_floor".into(),
                albedo_rgba: [42, 46, 58, 255],
                night_rgba: Some([22, 26, 36, 255]),
                emissive: 0,
                roughness: 205,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
        ],
    }
    .to_material_palette();

    let rig = RigTemplate {
        id: format!("{id}_rig"),
        walk_reference_speed: 1.0,
        bones: vec![RigBoneSpec {
            id: "root".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: voxlet_format::BoneVisual::Brick {
                brick_id: id.into(),
                default_frame: 0,
            },
        }],
        clips: vec![],
    };

    let pack = VoxletAssetPack {
        meta: AssetPackMeta {
            id: id.into(),
            name: format!("{id} Sparse Surface Brick"),
            version: "1.0.0".into(),
            author: "voxlet bake-mesh".into(),
            license: "MIT".into(),
            description: format!(
                "Sparse 8^3 micro-voxel surface shell ({}x{}x{}, {} active voxels, {:.1}% block occupancy).",
                brick.dims[0],
                brick.dims[1],
                brick.dims[2],
                report.active_voxels,
                report.occupancy_ratio * 100.0
            ),
            tags: vec!["3d-surface".into(), "sparse-voxel".into(), "baked".into()],
        },
        palette: Some(pal.clone()),
        bricks: vec![brick.clone()],
        cards: vec![],
        rigs: vec![rig.clone()],
    };

    if let Some(parent) = out_pack_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| CompileError::Io {
                path: parent.display().to_string(),
                message: e.to_string(),
            })?;
        }
    }
    let encoded_pack = pack.encode_vxpack()?;
    fs::write(out_pack_path, encoded_pack).map_err(|e| CompileError::Io {
        path: out_pack_path.display().to_string(),
        message: e.to_string(),
    })?;

    if let Some(scene_out) = out_scene_path {
        let recipe = SceneRecipeSpec {
            meta: BundleMetadata {
                id: format!("{id}-stage"),
                title: format!("{id} — Sparse Micro-Voxel Surface Stage"),
                author: "voxlet bake-mesh".into(),
                description: "Baked sparse surface shell rendered via 2-level empty-skipping 3D-DDA.".into(),
            },
            packs: vec![],
            palette: None,
            environment: EnvironmentSpec {
                world_min: [-max_dim, -max_dim, 0.0],
                world_max: [max_dim, max_dim, max_dim + 16.0],
                base_ground_z: 0.0,
                silk_bg_day_rgba: [232, 240, 250, 255],
                silk_bg_night_rgba: [14, 20, 36, 255],
                ..EnvironmentSpec::default()
            },
            world_ops: vec![],
            extra_bricks: vec![brick],
            extra_cards: vec![],
            placed_cards: vec![],
            extra_rigs: vec![rig],
            splines: vec![],
            actors: vec![SceneActorSpec {
                id: "baked_mesh".into(),
                role_tag: "sculpture".into(),
                rig_id: format!("{id}_rig"),
                initial_position: [0.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 100,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: voxlet_format::ActorBehavior::Stationary {
                    clip_id: String::new(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: vec![],
            camera_presets: vec![CameraPreset {
                id: "surface_overview".into(),
                name: "Front Surface View".into(),
                target: [0.0, 0.0, height_z * 0.5],
                yaw_rad: 0.42,
                pitch_rad: 0.28,
                ortho_height_voxels: (max_dim * 1.18).max(32.0),
            }],
            scroll_tour: vec![],
        };
        let mut bundle = crate::recipe::compile_recipe(&recipe);
        bundle.palette = pal;
        if let Some(parent) = scene_out.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| CompileError::Io {
                    path: parent.display().to_string(),
                    message: e.to_string(),
                })?;
            }
        }
        fs::write(scene_out, bundle.encode_vxc()?).map_err(|e| CompileError::Io {
            path: scene_out.display().to_string(),
            message: e.to_string(),
        })?;
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glb_applies_node_transform_and_flips_uv_v() {
        // Build a minimal GLB v2 containing 1 triangle with a node translation + scale + UV (0.25, 0.2)
        let mut bin = Vec::new();
        for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        let uv_off = bin.len();
        for f in [0.25f32, 0.2, 0.5, 0.2, 0.25, 0.8] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        let json = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0, "translation": [2.0, 3.0, 4.0], "scale": [2.0, 2.0, 2.0] }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "TEXCOORD_0": 1 } }] }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": uv_off },
                { "buffer": 0, "byteOffset": uv_off, "byteLength": 24 }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2" }
            ]
        });
        let mut json_bytes = serde_json::to_vec(&json).unwrap();
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut glb = Vec::with_capacity(total_len);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
        glb.extend_from_slice(&bin);

        let loaded = load_glb_bytes(&glb, "unit.glb").unwrap();
        assert_eq!(loaded.triangles.len(), 1);
        let tri = &loaded.triangles[0];
        // Raw (0,0,0)*2 + (2,3,4) = (2,3,4) in Y-up -> (2, -4, 3) in Voxlet Z-up
        assert!((tri.pos[0] - Vec3::new(2.0, -4.0, 3.0)).length() < 1e-4);
        // Raw (1,0,0)*2 + (2,3,4) = (4,3,4) in Y-up -> (4, -4, 3) in Voxlet Z-up
        assert!((tri.pos[1] - Vec3::new(4.0, -4.0, 3.0)).length() < 1e-4);
        // UV v=0.2 flipped to 0.8
        assert!((tri.uv[0].x - 0.25).abs() < 1e-4);
        assert!((tri.uv[0].y - 0.8).abs() < 1e-4);
    }
}
