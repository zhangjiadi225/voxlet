//! Modeling-Grade 3D Surface Voxel Baker (`.glb` / `.vrm` / `.obj` -> `SparseSurfaceVolume`).
//!
//! Submodules:
//! - [`types`]    — Shared triangle/mesh/report types & linear/sRGB texture helpers.
//! - [`obj`]      — Wavefront `.obj` + `.mtl` importer.
//! - [`glb`]      — glTF 2.0 binary (`.glb`/`.vrm`) importer with node transforms, PBR & LBS skinning.
//! - [`voxelize`] — Conservative triangle rasterization, smooth crevice AO & `8×8×8` sparse packing.
//! - [`showroom`] — Adaptive dark-studio showroom stage, 4 point lights & 3D skeletal clips.

mod glb;
mod obj;
mod showroom;
mod types;
mod voxelize;

pub use glb::{load_glb_bytes, load_mesh_file};
pub use obj::load_obj_mesh;
pub use showroom::bake_mesh_file_to_outputs;
pub use types::{AlphaMode, BakeMeshReport, BakedTriangle, LoadedMesh};
pub use voxelize::bake_mesh_to_sparse_brick;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, Vec3};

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
