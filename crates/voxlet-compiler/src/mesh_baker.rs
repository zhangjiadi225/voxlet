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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

#[derive(Debug, Clone)]
pub struct BakedTriangle {
    pub pos: [Vec3; 3],
    pub norm: [Vec3; 3],
    pub uv: [Vec2; 3],
    /// Linear-space base color multiplier + alpha.
    pub base_color: [f32; 4],
    pub texture_idx: Option<usize>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub mr_texture_idx: Option<usize>,
    /// Linear-space emissive factor (already scaled by emissiveStrength).
    pub emissive_factor: [f32; 3],
    pub emissive_texture_idx: Option<usize>,
    pub uv_scale: Vec2,
    pub uv_offset: Vec2,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub is_glass: bool,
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
    rough: f32,
    metallic: f32,
    emissive: f32,
    count: f32,
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    c.clamp(0.0, 1.0).powf(2.2)
}

#[inline]
fn linear_to_srgb(c: f32) -> f32 {
    c.clamp(0.0, 1.0).powf(1.0 / 2.2)
}

fn sample_tex_rgba(tex: &RgbaImage, uv: Vec2) -> [f32; 4] {
    let w = tex.width().max(1) as f32;
    let h = tex.height().max(1) as f32;
    let u = uv.x.rem_euclid(1.0);
    let v = (1.0 - uv.y).rem_euclid(1.0);
    let x = (u * (w - 1.0)).round().clamp(0.0, w - 1.0) as u32;
    let y = (v * (h - 1.0)).round().clamp(0.0, h - 1.0) as u32;
    let p = tex.get_pixel(x, y);
    [
        p[0] as f32 / 255.0,
        p[1] as f32 / 255.0,
        p[2] as f32 / 255.0,
        p[3] as f32 / 255.0,
    ]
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
                                    cur_kd = [
                                        srgb_to_linear(r),
                                        srgb_to_linear(g),
                                        srgb_to_linear(b),
                                        1.0,
                                    ];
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
                            metallic_factor: 0.0,
                            roughness_factor: 0.62,
                            mr_texture_idx: None,
                            emissive_factor: [0.0, 0.0, 0.0],
                            emissive_texture_idx: None,
                            uv_scale: Vec2::ONE,
                            uv_offset: Vec2::ZERO,
                            alpha_mode: AlphaMode::Opaque,
                            alpha_cutoff: 0.5,
                            is_glass: false,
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

/// Rasterizes a loaded 3D mesh surface conservatively into a 2-level `8×8×8` `SparseSurfaceVolume`
/// preserving true-color RGB8 samples and smooth octahedral-encoded surface normals.
pub fn bake_mesh_to_sparse_brick(
    mesh: &LoadedMesh,
    brick_id: impl Into<String>,
    max_resolution: u16,
) -> (VoxelBrickAsset, BakeMeshReport) {
    let res = max_resolution.clamp(16, 384) as f32;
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

    let dims_x = ((extent.x * scale).ceil() as u16).saturating_add(2).clamp(8, 384);
    let dims_y = ((extent.y * scale).ceil() as u16).saturating_add(2).clamp(8, 384);
    let dims_z = ((extent.z * scale).ceil() as u16).saturating_add(2).clamp(8, 384);

    let mut accum: HashMap<(u16, u16, u16), VoxelAccum> = HashMap::new();

    for tri in &mesh.triangles {
        let p0 = (tri.pos[0] - bmin) * scale + Vec3::splat(1.0);
        let p1 = (tri.pos[1] - bmin) * scale + Vec3::splat(1.0);
        let p2 = (tri.pos[2] - bmin) * scale + Vec3::splat(1.0);
        let e1 = p1.distance(p0);
        let e2 = p2.distance(p0);
        let e3 = p2.distance(p1);
        let max_edge = e1.max(e2).max(e3);
        let steps = (max_edge / 0.35).ceil().clamp(1.0, 512.0) as i32;
        let tex = tri.texture_idx.and_then(|ti| mesh.textures.get(ti));
        let mr_tex = tri.mr_texture_idx.and_then(|ti| mesh.textures.get(ti));
        let em_tex = tri.emissive_texture_idx.and_then(|ti| mesh.textures.get(ti));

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

    // Precompute the 18 local 3x3x3 neighbor offsets (Manhattan distance 1..=2) for cavity AO.
    let mut ao_offsets = Vec::with_capacity(18);
    for dz in -1i32..=1 {
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let man = dx.abs() + dy.abs() + dz.abs();
                if (1..=2).contains(&man) {
                    ao_offsets.push((dx, dy, dz, Vec3::new(dx as f32, dy as f32, dz as f32).normalize()));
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

        // Smooth hemisphere crevice AO: only neighbors clearly *above* the local tangent plane
        // contribute, eliminating stair-step contour rings on smooth convex curves while keeping
        // deep contact shadows in wheel wells, skirt folds, and undercuts.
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
        // Pack metallic into Word 0 alpha (1..=255; legacy alpha=255 decodes as metallic=0.0).
        let meta_a = (255.0 - metallic * 254.0).round().clamp(1.0, 255.0) as u8;
        let rgba_u32 = u32::from_le_bytes([r, g, b, meta_a]);

        let oct = encode_octahedral_normal([unit_n.x, unit_n.y, unit_n.z]);
        let rough_u8 = (rough * 255.0).round() as u8;
        let emissive_u8 = (emissive * 255.0).round() as u8;
        let norm_u32 = u32::from_le_bytes([oct[0], oct[1], rough_u8, emissive_u8]);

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
        name: format!("{id}-showroom"),
        slots: vec![
            PaletteSlotEntry {
                index: 1,
                name: "stage_basalt".into(),
                albedo_rgba: [32, 38, 52, 255],
                night_rgba: Some([14, 18, 28, 255]),
                emissive: 0,
                roughness: 215,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
            PaletteSlotEntry {
                index: 2,
                name: "stage_tile".into(),
                albedo_rgba: [46, 55, 76, 255],
                night_rgba: Some([22, 28, 44, 255]),
                emissive: 0,
                roughness: 205,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
            PaletteSlotEntry {
                index: 3,
                name: "stage_neon_rim".into(),
                albedo_rgba: [68, 138, 255, 255],
                night_rgba: Some([96, 175, 255, 255]),
                emissive: 165,
                roughness: 120,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::Solid,
            },
            PaletteSlotEntry {
                index: 4,
                name: "pillar_metal".into(),
                albedo_rgba: [62, 70, 88, 255],
                night_rgba: Some([28, 34, 48, 255]),
                emissive: 0,
                roughness: 170,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::Solid,
            },
        ],
    }
    .to_material_palette();

    let quat_euler_zyx = |yaw: f32, pitch: f32, roll: f32| -> [f32; 4] {
        Quat::from_euler(glam::EulerRot::ZYX, yaw, pitch, roll)
            .normalize()
            .to_array()
    };

    let bob = (max_dim * 0.012).clamp(1.4, 3.6);
    let idle_clip = voxlet_format::MotionClip3D {
        id: "hero_idle".into(),
        duration_ms: 3600,
        mode: voxlet_format::LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![voxlet_format::BoneTrack {
            bone_id: "root".into(),
            keyframes: vec![
                voxlet_format::BoneKeyframe {
                    t: 0.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: quat_euler_zyx(0.0, 0.0, 0.0),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 0.25,
                    translation: [0.0, 0.0, bob * 0.75],
                    rotation_quat: quat_euler_zyx(0.28, 0.0, 0.045),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 0.5,
                    translation: [0.0, 0.0, bob],
                    rotation_quat: quat_euler_zyx(0.0, 0.0, 0.0),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 0.75,
                    translation: [0.0, 0.0, bob * 0.6],
                    rotation_quat: quat_euler_zyx(-0.28, 0.0, -0.045),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 1.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: quat_euler_zyx(0.0, 0.0, 0.0),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
            ],
        }],
    };

    let turntable_clip = voxlet_format::MotionClip3D {
        id: "turntable".into(),
        duration_ms: 6400,
        mode: voxlet_format::LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![voxlet_format::BoneTrack {
            bone_id: "root".into(),
            keyframes: (0..=8)
                .map(|i| {
                    let u = i as f32 / 8.0;
                    voxlet_format::BoneKeyframe {
                        t: u,
                        rotation_quat: quat_euler_zyx(u * std::f32::consts::TAU, 0.0, 0.0),
                        easing: voxlet_format::EasingKind::Linear,
                        ..Default::default()
                    }
                })
                .collect(),
        }],
    };

    let inspect_tilt_clip = voxlet_format::MotionClip3D {
        id: "inspect_tilt".into(),
        duration_ms: 5200,
        mode: voxlet_format::LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![voxlet_format::BoneTrack {
            bone_id: "root".into(),
            keyframes: (0..=8)
                .map(|i| {
                    let u = i as f32 / 8.0;
                    let ang = u * std::f32::consts::TAU;
                    voxlet_format::BoneKeyframe {
                        t: u,
                        translation: [0.0, 0.0, bob * 1.2 + (ang * 2.0).sin() * (bob * 0.55)],
                        rotation_quat: quat_euler_zyx(ang, 0.24 * ang.sin(), 0.0),
                        easing: voxlet_format::EasingKind::Linear,
                        ..Default::default()
                    }
                })
                .collect(),
        }],
    };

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
        clips: vec![idle_clip, turntable_clip, inspect_tilt_clip],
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
        let half_s = ((max_dim * 0.62).round() as i32).clamp(48, 224);
        let hf = half_s as f32;
        let light_pos = hf - 6.0;
        let tile_period = ((max_dim / 20.0).round() as i32).clamp(6, 16);
        let pillar_h = ((max_dim * 0.11).round() as i32).clamp(12, 34);
        let pillar_w = if max_dim >= 220.0 { 2 } else { 1 };
        let light_z = (pillar_h as f32) + max_dim * 0.18;
        let light_radius = max_dim * 1.85;
        let p_in = 3;
        let world_ops = vec![
            crate::recipe::CsgRecipeOp::DitheredBox {
                min: [-half_s, -half_s, 0],
                max: [half_s, half_s, 1],
                material_primary: 1,
                material_alt: 2,
                period: tile_period,
            },
            // Glowing perimeter rim bars at z = 1
            crate::recipe::CsgRecipeOp::FillBox {
                min: [-half_s, -half_s, 1],
                max: [half_s, -half_s, 1],
                material: 3,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [-half_s, half_s, 1],
                max: [half_s, half_s, 1],
                material: 3,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [-half_s, -half_s, 1],
                max: [-half_s, half_s, 1],
                material: 3,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [half_s, -half_s, 1],
                max: [half_s, half_s, 1],
                material: 3,
            },
            // 4 corner studio lighting bollards with glowing caps
            crate::recipe::CsgRecipeOp::FillBox {
                min: [-half_s + p_in, -half_s + p_in, 2],
                max: [-half_s + p_in + pillar_w, -half_s + p_in + pillar_w, pillar_h],
                material: 4,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [-half_s + p_in, -half_s + p_in, pillar_h + 1],
                max: [-half_s + p_in + pillar_w, -half_s + p_in + pillar_w, pillar_h + 2],
                material: 3,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [half_s - p_in - pillar_w, -half_s + p_in, 2],
                max: [half_s - p_in, -half_s + p_in + pillar_w, pillar_h],
                material: 4,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [half_s - p_in - pillar_w, -half_s + p_in, pillar_h + 1],
                max: [half_s - p_in, -half_s + p_in + pillar_w, pillar_h + 2],
                material: 3,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [-half_s + p_in, half_s - p_in - pillar_w, 2],
                max: [-half_s + p_in + pillar_w, half_s - p_in, pillar_h],
                material: 4,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [-half_s + p_in, half_s - p_in - pillar_w, pillar_h + 1],
                max: [-half_s + p_in + pillar_w, half_s - p_in, pillar_h + 2],
                material: 3,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [half_s - p_in - pillar_w, half_s - p_in - pillar_w, 2],
                max: [half_s - p_in, half_s - p_in, pillar_h],
                material: 4,
            },
            crate::recipe::CsgRecipeOp::FillBox {
                min: [half_s - p_in - pillar_w, half_s - p_in - pillar_w, pillar_h + 1],
                max: [half_s - p_in, half_s - p_in, pillar_h + 2],
                material: 3,
            },
        ];

        let target_z = 2.0 + height_z * 0.45;
        let tour_h = (max_dim * 1.42).max(40.0);
        let recipe = SceneRecipeSpec {
            meta: BundleMetadata {
                id: format!("{id}-stage"),
                title: format!("{id} — 3D Sparse Surface Showroom"),
                author: "voxlet bake-mesh".into(),
                description:
                    "Baked sparse surface shell on a lighted voxel showroom stage with 3D skeletal animations.".into(),
            },
            packs: vec![],
            palette: None,
            environment: EnvironmentSpec {
                world_min: [-hf - 8.0, -hf - 8.0, 0.0],
                world_max: [hf + 8.0, hf + 8.0, max_dim + 24.0],
                base_ground_z: 2.0,
                lights: vec![
                    voxlet_format::PointLightSpec {
                        position: [-light_pos, -light_pos, light_z],
                        color_rgb: [0.45, 0.78, 1.0],
                        radius: light_radius,
                        intensity: 1.35,
                        flicker_phase: 0.0,
                    },
                    voxlet_format::PointLightSpec {
                        position: [light_pos, -light_pos, light_z],
                        color_rgb: [1.0, 0.78, 0.52],
                        radius: light_radius,
                        intensity: 1.35,
                        flicker_phase: 0.0,
                    },
                    voxlet_format::PointLightSpec {
                        position: [-light_pos, light_pos, light_z],
                        color_rgb: [0.55, 0.72, 1.0],
                        radius: light_radius,
                        intensity: 1.35,
                        flicker_phase: 0.0,
                    },
                    voxlet_format::PointLightSpec {
                        position: [light_pos, light_pos, light_z],
                        color_rgb: [1.0, 0.82, 0.62],
                        radius: light_radius,
                        intensity: 1.35,
                        flicker_phase: 0.0,
                    },
                ],
                silk_bg_day_rgba: [30, 36, 48, 255],
                silk_bg_night_rgba: [10, 14, 24, 255],
                ..EnvironmentSpec::default()
            },
            world_ops,
            extra_bricks: vec![brick],
            extra_cards: vec![],
            placed_cards: vec![],
            extra_rigs: vec![rig],
            splines: vec![],
            actors: vec![SceneActorSpec {
                id: "baked_mesh".into(),
                role_tag: "sculpture".into(),
                rig_id: format!("{id}_rig"),
                initial_position: [0.0, 0.0, 2.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 100,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: voxlet_format::ActorBehavior::Stationary {
                    clip_id: "hero_idle".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: vec![],
            camera_presets: vec![
                CameraPreset {
                    id: "surface_overview".into(),
                    name: "Hero 3/4".into(),
                    target: [0.0, 0.0, target_z],
                    yaw_rad: 0.52,
                    pitch_rad: 0.30,
                    ortho_height_voxels: tour_h,
                },
                CameraPreset {
                    id: "low_hero".into(),
                    name: "Low Dynamic".into(),
                    target: [0.0, 0.0, target_z * 0.85],
                    yaw_rad: -0.45,
                    pitch_rad: 0.14,
                    ortho_height_voxels: (max_dim * 1.22).max(36.0),
                },
                CameraPreset {
                    id: "side_profile".into(),
                    name: "Side Profile".into(),
                    target: [0.0, 0.0, target_z],
                    yaw_rad: 1.57,
                    pitch_rad: 0.18,
                    ortho_height_voxels: (max_dim * 1.32).max(38.0),
                },
                CameraPreset {
                    id: "top_down".into(),
                    name: "Top Blueprint".into(),
                    target: [0.0, 0.0, target_z],
                    yaw_rad: 0.0,
                    pitch_rad: 1.15,
                    ortho_height_voxels: (max_dim * 1.55).max(44.0),
                },
            ],
            scroll_tour: (0..=4)
                .map(|i| voxlet_format::CameraKeyframe {
                    time_ms: i * 2000,
                    target: [0.0, 0.0, target_z],
                    yaw_rad: (i as f32) * std::f32::consts::FRAC_PI_2,
                    pitch_rad: 0.28,
                    ortho_height_voxels: tour_h,
                    easing: voxlet_format::EasingKind::Linear,
                })
                .collect(),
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

    #[test]
    fn pbr_metallic_roughness_emissive_roundtrips_in_sparse_brick() {
        let mut tri = BakedTriangle {
            pos: [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            norm: [Vec3::Z, Vec3::Z, Vec3::Z],
            uv: [Vec2::ZERO, Vec2::X, Vec2::Y],
            base_color: [0.8, 0.1, 0.1, 1.0],
            texture_idx: None,
            metallic_factor: 1.0,
            roughness_factor: 0.25,
            mr_texture_idx: None,
            emissive_factor: [0.9, 0.45, 0.0],
            emissive_texture_idx: None,
            uv_scale: Vec2::ONE,
            uv_offset: Vec2::ZERO,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            is_glass: false,
        };
        let (brick, rep) = bake_mesh_to_sparse_brick(
            &LoadedMesh {
                triangles: vec![tri.clone()],
                textures: vec![],
            },
            "pbr_test",
            24,
        );
        assert!(rep.active_voxels > 0);
        let sparse = brick.frames[0].sparse_surface.as_ref().unwrap();
        let mut found = false;
        for blk in &sparse.blocks {
            for pair in blk.as_chunks::<2>().0 {
                let rgba = pair[0].to_le_bytes();
                if rgba[3] > 0 {
                    // metallic=1.0 -> meta_a=1
                    assert_eq!(rgba[3], 1);
                    let meta = pair[1].to_le_bytes();
                    // roughness=0.25 -> ~64
                    assert!((meta[2] as i32 - 64).abs() <= 2);
                    // emissive=0.9/1.5=0.6 -> ~153
                    assert!((meta[3] as i32 - 153).abs() <= 2);
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        assert!(found);

        // Verify legacy non-metallic default keeps alpha = 255
        tri.metallic_factor = 0.0;
        tri.emissive_factor = [0.0, 0.0, 0.0];
        let (brick2, _) = bake_mesh_to_sparse_brick(
            &LoadedMesh {
                triangles: vec![tri],
                textures: vec![],
            },
            "dielectric_test",
            24,
        );
        let sparse2 = brick2.frames[0].sparse_surface.as_ref().unwrap();
        let mut found2 = false;
        for blk in &sparse2.blocks {
            for pair in blk.as_chunks::<2>().0 {
                let rgba = pair[0].to_le_bytes();
                if rgba[3] > 0 {
                    assert_eq!(rgba[3], 255);
                    found2 = true;
                    break;
                }
            }
            if found2 {
                break;
            }
        }
        assert!(found2);
    }
}
