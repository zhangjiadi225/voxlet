//! Modeling-Grade 3D Surface Voxel Baker (`.glb` / `.vrm` / `.obj` -> `SparseSurfaceVolume`).
//!
//! Submodules:
//! - [`types`]    — Shared triangle/mesh/report types & linear/sRGB texture helpers.
//! - [`obj`]      — Wavefront `.obj` + `.mtl` importer.
//! - [`glb`]      — glTF 2.0 binary (`.glb`/`.vrm`) importer with node transforms, PBR, skinning & animations.
//! - [`anim`]     — Multi-bone `Parts` and multi-frame `Frames` sparse animation bakers.
//! - [`retarget`] — Canonical humanoid bone classifier (VRM/Mixamo/Rigify) & loop-seamless clip generator.
//! - [`voxelize`] — Conservative triangle rasterization, smooth crevice AO & `8×8×8` sparse packing.
//! - [`showroom`] — Adaptive dark-studio showroom stage, 4 point lights & 3D skeletal clips.

mod anim;
mod glb;
mod obj;
mod retarget;
mod showroom;
mod types;
mod voxelize;

pub use anim::{bake_animated_glb_frames, bake_animated_glb_parts};
pub use glb::{load_animated_glb_bytes, load_animated_glb_file, load_glb_bytes, load_mesh_file};
pub use obj::load_obj_mesh;
pub use retarget::{
    classify_humanoid_bone, generate_retargeted_humanoid_clips, load_and_retarget_glb_clips,
    retarget_glb_animations_to_rig, CanonicalBone,
};
pub use showroom::{bake_mesh_file_to_outputs, bake_mesh_file_with_anim_options};
pub(crate) use showroom::{build_showroom_from_parts, build_showroom_stage_bundle};
pub use types::{
    AlphaMode, BakeAnimMode, BakeAnimOptions, BakeMeshReport, BakedTriangle, GlbAnimChannel,
    GlbAnimInterpolation, GlbAnimProperty, GlbAnimationClip, GlbJointSpec, LoadedAnimatedGlb,
    LoadedMesh, SkinnedBakedTriangle,
};
pub use voxelize::bake_mesh_to_sparse_brick;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Quat, Vec2, Vec3};
    use voxlet_format::{BoneVisual, RigBoneSpec, VoxletLimits};

    fn pack_glb(json: serde_json::Value, bin: &[u8]) -> Vec<u8> {
        let mut json_bytes = serde_json::to_vec(&json).unwrap();
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let mut padded_bin = bin.to_vec();
        while !padded_bin.len().is_multiple_of(4) {
            padded_bin.push(0);
        }
        let total_len = 12 + 8 + json_bytes.len() + 8 + padded_bin.len();
        let mut glb = Vec::with_capacity(total_len);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(padded_bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
        glb.extend_from_slice(&padded_bin);
        glb
    }

    /// Builds a synthetic 2-bone skinned + animated humanoid GLB with `RightUpperArm` listed
    /// before its parent `Hips` to also exercise topological joint sorting and weight remapping.
    fn build_synthetic_two_bone_glb() -> Vec<u8> {
        let mut bin = Vec::new();
        let push_f32s = |buf: &mut Vec<u8>, vals: &[f32]| -> (usize, usize) {
            let off = buf.len();
            for &v in vals {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            (off, buf.len() - off)
        };
        let push_u8s = |buf: &mut Vec<u8>, vals: &[u8]| -> (usize, usize) {
            let off = buf.len();
            buf.extend_from_slice(vals);
            while !buf.len().is_multiple_of(4) {
                buf.push(0);
            }
            (off, vals.len())
        };

        // 2 triangles: tri 0 bound to Hips (skin joint 1), tri 1 bound to RightUpperArm (skin joint 0)
        let (pos_off, pos_len) = push_f32s(
            &mut bin,
            &[
                // Tri 0 (torso near origin)
                -0.4, 0.0, 0.0, //
                0.4, 0.0, 0.0, //
                0.0, 1.0, 0.0, //
                // Tri 1 (arm extending right from shoulder at y=1.0)
                0.4, 0.8, 0.0, //
                1.2, 0.8, 0.0, //
                0.8, 1.4, 0.0, //
            ],
        );
        // skin.joints = [node 2 (RightUpperArm), node 1 (Hips)]
        let (j_off, j_len) = push_u8s(
            &mut bin,
            &[
                1, 0, 0, 0, // v0 -> Hips
                1, 0, 0, 0, // v1 -> Hips
                1, 0, 0, 0, // v2 -> Hips
                0, 0, 0, 0, // v3 -> RightUpperArm
                0, 0, 0, 0, // v4 -> RightUpperArm
                0, 0, 0, 0, // v5 -> RightUpperArm
            ],
        );
        let (w_off, w_len) = push_f32s(
            &mut bin,
            &[
                1.0, 0.0, 0.0, 0.0, //
                1.0, 0.0, 0.0, 0.0, //
                1.0, 0.0, 0.0, 0.0, //
                1.0, 0.0, 0.0, 0.0, //
                1.0, 0.0, 0.0, 0.0, //
                1.0, 0.0, 0.0, 0.0, //
            ],
        );
        let ibm_arm = Mat4::from_translation(Vec3::new(-0.4, -0.9, 0.0));
        let ibm_hips = Mat4::IDENTITY;
        let mut ibm_vals = Vec::with_capacity(32);
        ibm_vals.extend_from_slice(&ibm_arm.to_cols_array());
        ibm_vals.extend_from_slice(&ibm_hips.to_cols_array());
        let (ibm_off, ibm_len) = push_f32s(&mut bin, &ibm_vals);

        let (t_off, t_len) = push_f32s(&mut bin, &[0.0, 0.5, 1.0]);
        let q0 = Quat::IDENTITY.to_array();
        let q1 = Quat::from_rotation_z(0.6).to_array();
        let mut r_vals = Vec::with_capacity(12);
        r_vals.extend_from_slice(&q0);
        r_vals.extend_from_slice(&q1);
        r_vals.extend_from_slice(&q0);
        let (r_off, r_len) = push_f32s(&mut bin, &r_vals);

        let json = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0, 1] }],
            "nodes": [
                { "name": "BodyMesh", "mesh": 0, "skin": 0 },
                { "name": "Hips", "children": [2], "translation": [0.0, 0.0, 0.0] },
                { "name": "RightUpperArm", "translation": [0.4, 0.9, 0.0] }
            ],
            "skins": [{
                "joints": [2, 1],
                "inverseBindMatrices": 3
            }],
            "meshes": [{
                "primitives": [{
                    "attributes": {
                        "POSITION": 0,
                        "JOINTS_0": 1,
                        "WEIGHTS_0": 2
                    }
                }]
            }],
            "animations": [{
                "name": "WaveTest",
                "samplers": [{ "input": 4, "output": 5, "interpolation": "LINEAR" }],
                "channels": [{ "sampler": 0, "target": { "node": 2, "path": "rotation" } }]
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len },
                { "buffer": 0, "byteOffset": j_off, "byteLength": j_len },
                { "buffer": 0, "byteOffset": w_off, "byteLength": w_len },
                { "buffer": 0, "byteOffset": ibm_off, "byteLength": ibm_len },
                { "buffer": 0, "byteOffset": t_off, "byteLength": t_len },
                { "buffer": 0, "byteOffset": r_off, "byteLength": r_len }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 6, "type": "VEC3" },
                { "bufferView": 1, "componentType": 5121, "count": 6, "type": "VEC4" },
                { "bufferView": 2, "componentType": 5126, "count": 6, "type": "VEC4" },
                { "bufferView": 3, "componentType": 5126, "count": 2, "type": "MAT4" },
                { "bufferView": 4, "componentType": 5126, "count": 3, "type": "SCALAR" },
                { "bufferView": 5, "componentType": 5126, "count": 3, "type": "VEC4" }
            ]
        });

        pack_glb(json, &bin)
    }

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

    #[test]
    fn load_animated_glb_parses_topological_joints_and_channels() {
        let glb = build_synthetic_two_bone_glb();
        let loaded = load_animated_glb_bytes(&glb, "two_bone.glb").unwrap();
        assert_eq!(loaded.joints.len(), 2);
        // Must be topologically sorted: Hips (parent=None) before RightUpperArm (parent=Some(0)).
        assert_eq!(loaded.joints[0].name, "Hips");
        assert_eq!(loaded.joints[0].parent_joint_idx, None);
        assert_eq!(loaded.joints[1].name, "RightUpperArm");
        assert_eq!(loaded.joints[1].parent_joint_idx, Some(0));
        // glTF (0.4, 0.9, 0.0) -> Voxlet Z-up (0.4, 0.0, 0.9)
        let arm_t = Vec3::from_array(loaded.joints[1].rest_translation);
        assert!((arm_t - Vec3::new(0.4, 0.0, 0.9)).length() < 1e-4);

        // Per-vertex joint indices must be remapped to sorted order.
        assert_eq!(loaded.skinned_tris.len(), 2);
        assert_eq!(loaded.skinned_tris[0].joints[0][0], 0); // Hips
        assert_eq!(loaded.skinned_tris[1].joints[0][0], 1); // RightUpperArm

        assert_eq!(loaded.animations.len(), 1);
        assert_eq!(loaded.animations[0].name, "WaveTest");
        assert!((loaded.animations[0].duration_sec - 1.0).abs() < 1e-4);
        assert_eq!(loaded.animations[0].channels.len(), 1);
        let ch = &loaded.animations[0].channels[0];
        assert_eq!(ch.joint_node_idx, 2);
        assert_eq!(ch.property, GlbAnimProperty::Rotation);
        assert_eq!(ch.interpolation, GlbAnimInterpolation::Linear);
        assert_eq!(ch.times.len(), 3);
        assert_eq!(ch.values.len(), 3);
        // glTF Z-rotation converts to Voxlet -Y rotation: (0, -sin(0.3), 0, cos(0.3))
        let q1 = Quat::from_array(ch.values[1]);
        assert!((q1.y + 0.3f32.sin()).abs() < 1e-4);
        assert!((q1.w - 0.3f32.cos()).abs() < 1e-4);
    }

    #[test]
    fn anim_parts_mode_emits_valid_multibone_vxc() {
        let glb = build_synthetic_two_bone_glb();
        let loaded = load_animated_glb_bytes(&glb, "two_bone.glb").unwrap();
        let (bricks, rig, report) = bake_animated_glb_parts(&loaded, "hero", 32);
        assert_eq!(bricks.len(), 2);
        assert_eq!(rig.bones.len(), 2);
        assert_eq!(rig.clips.len(), 1);
        assert_eq!(rig.clips[0].id, "wavetest");
        assert!(report.active_voxels > 0);

        let bundle = voxlet_format::VoxletWorldBundle {
            meta: voxlet_format::BundleMetadata {
                id: "parts-test".into(),
                title: "Parts Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: voxlet_format::MaterialPalette::default(),
            environment: voxlet_format::EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks,
            cards: Vec::new(),
            placed_cards: Vec::new(),
            rigs: vec![rig],
            splines: Vec::new(),
            actors: Vec::new(),
            director_cues: Vec::new(),
            camera_presets: Vec::new(),
            scroll_tour: Vec::new(),
        };
        let limits = VoxletLimits::default();
        let val = crate::validator::validate_world_bundle(&bundle, &limits);
        assert!(val.is_valid(), "validation errors: {:?}", val.errors);
        let encoded = bundle.encode_vxc().unwrap();
        let decoded = voxlet_format::VoxletWorldBundle::decode_vxc(&encoded, &limits).unwrap();
        assert_eq!(decoded.bricks.len(), 2);
        assert_eq!(decoded.rigs[0].bones.len(), 2);
    }

    #[test]
    fn anim_frames_mode_emits_valid_multiframe_vxc() {
        let glb = build_synthetic_two_bone_glb();
        let loaded = load_animated_glb_bytes(&glb, "two_bone.glb").unwrap();
        let (brick, rig, report) = bake_animated_glb_frames(&loaded, "hero_frames", 24, 6.0);
        assert!(brick.frames.len() >= 2);
        assert_eq!(rig.bones.len(), 1);
        assert_eq!(rig.clips.len(), 1);
        assert_eq!(rig.clips[0].tracks[0].keyframes.len(), brick.frames.len());
        assert!(report.active_voxels > 0);

        let bundle = voxlet_format::VoxletWorldBundle {
            meta: voxlet_format::BundleMetadata {
                id: "frames-test".into(),
                title: "Frames Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: voxlet_format::MaterialPalette::default(),
            environment: voxlet_format::EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks: vec![brick],
            cards: Vec::new(),
            placed_cards: Vec::new(),
            rigs: vec![rig],
            splines: Vec::new(),
            actors: Vec::new(),
            director_cues: Vec::new(),
            camera_presets: Vec::new(),
            scroll_tour: Vec::new(),
        };
        let limits = VoxletLimits::default();
        let val = crate::validator::validate_world_bundle(&bundle, &limits);
        assert!(val.is_valid(), "validation errors: {:?}", val.errors);
        let encoded = bundle.encode_vxc().unwrap();
        let decoded = voxlet_format::VoxletWorldBundle::decode_vxc(&encoded, &limits).unwrap();
        assert!(decoded.bricks[0].frames.len() >= 2);
    }

    #[test]
    fn retarget_classifies_vrm_mixamo_rigify_and_generates_valid_loops() {
        // VRM names
        assert_eq!(classify_humanoid_bone("hips"), Some(CanonicalBone::Hips));
        assert_eq!(
            classify_humanoid_bone("J_Bip_L_UpperArm"),
            Some(CanonicalBone::LeftUpperArm)
        );
        assert_eq!(
            classify_humanoid_bone("J_Bip_R_LowerLeg"),
            Some(CanonicalBone::RightLowerLeg)
        );
        // Mixamo names
        assert_eq!(
            classify_humanoid_bone("mixamorig:Hips"),
            Some(CanonicalBone::Hips)
        );
        assert_eq!(
            classify_humanoid_bone("mixamorig:RightForeArm"),
            Some(CanonicalBone::RightLowerArm)
        );
        assert_eq!(
            classify_humanoid_bone("mixamorig1:LeftUpLeg"),
            Some(CanonicalBone::LeftUpperLeg)
        );
        // Blender Rigify names
        assert_eq!(
            classify_humanoid_bone("DEF-spine.002"),
            Some(CanonicalBone::Chest)
        );
        assert_eq!(
            classify_humanoid_bone("upper_arm.L"),
            Some(CanonicalBone::LeftUpperArm)
        );
        assert_eq!(
            classify_humanoid_bone("shin.R"),
            Some(CanonicalBone::RightLowerLeg)
        );
        assert_eq!(classify_humanoid_bone("tail_tip"), None);

        // Non-humanoid rig returns empty Vec.
        let non_humanoid = vec![RigBoneSpec {
            id: "root".into(),
            parent_index: None,
            rest_offset: [0.0; 3],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0; 3],
            visual: BoneVisual::Empty,
        }];
        assert!(generate_retargeted_humanoid_clips(&non_humanoid).is_empty());

        // Humanoid rig generates all 6 loop-valid clips passing validate_world_bundle.
        let names = [
            ("Hips", None),
            ("Spine", Some(0)),
            ("Chest", Some(1)),
            ("Head", Some(2)),
            ("LeftUpperArm", Some(2)),
            ("RightUpperArm", Some(2)),
            ("LeftLowerArm", Some(4)),
            ("RightLowerArm", Some(5)),
            ("LeftUpperLeg", Some(0)),
            ("RightUpperLeg", Some(0)),
            ("LeftLowerLeg", Some(8)),
            ("RightLowerLeg", Some(9)),
        ];
        let bones: Vec<RigBoneSpec> = names
            .iter()
            .map(|(n, p)| RigBoneSpec {
                id: (*n).into(),
                parent_index: *p,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Empty,
            })
            .collect();
        let clips = generate_retargeted_humanoid_clips(&bones);
        let clip_ids: Vec<&str> = clips.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            clip_ids,
            vec!["idle", "walk", "wave", "jump", "dance", "coding"]
        );

        let bundle = voxlet_format::VoxletWorldBundle {
            meta: voxlet_format::BundleMetadata {
                id: "retarget-test".into(),
                title: "Retarget Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: voxlet_format::MaterialPalette::default(),
            environment: voxlet_format::EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks: Vec::new(),
            cards: Vec::new(),
            placed_cards: Vec::new(),
            rigs: vec![voxlet_format::RigTemplate {
                id: "humanoid".into(),
                walk_reference_speed: 1.0,
                bones,
                clips,
            }],
            splines: Vec::new(),
            actors: Vec::new(),
            director_cues: Vec::new(),
            camera_presets: Vec::new(),
            scroll_tour: Vec::new(),
        };
        let val = crate::validator::validate_world_bundle(&bundle, &VoxletLimits::default());
        assert!(val.is_valid(), "validation errors: {:?}", val.errors);
    }
}
