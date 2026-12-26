use std::collections::HashMap;
use std::fs;
use std::path::Path;

use glam::{Vec2, Vec3};
use image::RgbaImage;

use super::types::{srgb_to_linear, AlphaMode, BakedTriangle, LoadedMesh};
use crate::pack::CompileError;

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
                        let n0 = tri_v[0]
                            .2
                            .and_then(|k| normals.get(k).copied())
                            .unwrap_or(face_n);
                        let n1 = tri_v[1]
                            .2
                            .and_then(|k| normals.get(k).copied())
                            .unwrap_or(face_n);
                        let n2 = tri_v[2]
                            .2
                            .and_then(|k| normals.get(k).copied())
                            .unwrap_or(face_n);
                        let u0 = tri_v[0]
                            .1
                            .and_then(|k| uvs.get(k).copied())
                            .unwrap_or(Vec2::ZERO);
                        let u1 = tri_v[1]
                            .1
                            .and_then(|k| uvs.get(k).copied())
                            .unwrap_or(Vec2::ZERO);
                        let u2 = tri_v[2]
                            .1
                            .and_then(|k| uvs.get(k).copied())
                            .unwrap_or(Vec2::ZERO);
                        triangles.push(BakedTriangle {
                            pos: [p0, p1, p2],
                            norm: [n0, n1, n2],
                            uv: [u0, u1, u2],
                            color: [[1.0; 4]; 3],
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
                            double_sided: false,
                            is_unlit: false,
                            provenance: None,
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
