use std::fs;
use std::path::PathBuf;

use glam::{Mat4, Quat, Vec3};
use serde_json::{json, Value};
use voxlet_compiler::pipelines::mesh::{
    bake_animated_glb_parts, bake_mesh_file_with_anim_options, load_animated_glb_file,
    retarget_glb_animations_to_rig, BakeAnimMode, BakeAnimOptions,
};
use voxlet_compiler::validator::{validate_asset_pack, validate_world_bundle};
use voxlet_format::{
    BoneTrack, LoopMode, MotionClip3D, VoxletAssetPack, VoxletLimits, VoxletWorldBundle,
};

struct TempPaths(Vec<PathBuf>);

impl TempPaths {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn path(&mut self, name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("voxlet_retarget_{}_{}", std::process::id(), name));
        self.0.push(p.clone());
        p
    }
}

impl Drop for TempPaths {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

#[derive(Clone)]
struct JointDef {
    name: &'static str,
    parent: Option<usize>,
    rest_translation: [f32; 3],
    rest_rotation: Quat,
    box_min: [f32; 3],
    box_max: [f32; 3],
    base_color: [f32; 4],
}

enum AnimValues {
    Translation(Vec<[f32; 3]>),
    Rotation(Vec<Quat>),
}

struct AnimChannelDef {
    joint_idx: usize,
    times: Vec<f32>,
    values: AnimValues,
}

struct AnimClipDef {
    name: &'static str,
    channels: Vec<AnimChannelDef>,
}

fn push_aligned_f32s(bin: &mut Vec<u8>, vals: &[f32]) -> (usize, usize) {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let off = bin.len();
    for &v in vals {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    (off, bin.len() - off)
}

fn push_aligned_u16s(bin: &mut Vec<u8>, vals: &[u16]) -> (usize, usize) {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let off = bin.len();
    for &v in vals {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let len = bin.len() - off;
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    (off, len)
}

fn push_aligned_u8s(bin: &mut Vec<u8>, vals: &[u8]) -> (usize, usize) {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let off = bin.len();
    bin.extend_from_slice(vals);
    let len = vals.len();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    (off, len)
}

fn pack_glb(json_doc: Value, bin: &[u8]) -> Vec<u8> {
    let mut json_bytes = serde_json::to_vec(&json_doc).expect("serialize glTF JSON");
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

/// Generates an axis-aligned 3D box (24 vertices, 12 triangles, outward normals & UVs) in glTF Y-up space.
fn build_box_mesh(min: [f32; 3], max: [f32; 3]) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u16>) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        // +Z front
        (
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 0.0, 1.0],
        ),
        // -Z back
        (
            [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
            [0.0, 0.0, -1.0],
        ),
        // +X right
        (
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [1.0, 0.0, 0.0],
        ),
        // -X left
        (
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [-1.0, 0.0, 0.0],
        ),
        // +Y top
        (
            [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
            [0.0, 1.0, 0.0],
        ),
        // -Y bottom
        (
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [0.0, -1.0, 0.0],
        ),
    ];

    let mut positions = Vec::with_capacity(24 * 3);
    let mut normals = Vec::with_capacity(24 * 3);
    let mut uvs = Vec::with_capacity(24 * 2);
    let mut indices = Vec::with_capacity(36);

    for (fi, (corners, norm)) in faces.iter().enumerate() {
        let base = (fi * 4) as u16;
        for c in corners {
            positions.extend_from_slice(c);
            normals.extend_from_slice(norm);
        }
        uvs.extend_from_slice(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (positions, normals, uvs, indices)
}

/// Builds a spec-compliant glTF 2.0 `.glb` binary for a multi-bone skinned humanoid with
/// per-limb colored box geometry, exact inverse bind matrices, and optional keyframed animations.
fn build_humanoid_glb(joints: &[JointDef], clips: &[AnimClipDef]) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();

    let mut push_accessor =
        |off: usize, len: usize, comp_type: u32, count: usize, acc_type: &str| -> usize {
            let bv_idx = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": off,
                "byteLength": len,
            }));
            let acc_idx = accessors.len();
            accessors.push(json!({
                "bufferView": bv_idx,
                "componentType": comp_type,
                "count": count,
                "type": acc_type,
            }));
            acc_idx
        };

    // Build one primitive + material per joint box, skinned 100% to that joint.
    let mut primitives: Vec<Value> = Vec::with_capacity(joints.len());
    let mut materials: Vec<Value> = Vec::with_capacity(joints.len());

    for (ji, j) in joints.iter().enumerate() {
        let (pos, norm, uv, idx) = build_box_mesh(j.box_min, j.box_max);
        let vert_count = pos.len() / 3;
        let mut joints_0 = Vec::with_capacity(vert_count * 4);
        let mut weights_0 = Vec::with_capacity(vert_count * 4);
        for _ in 0..vert_count {
            joints_0.extend_from_slice(&[ji as u8, 0, 0, 0]);
            weights_0.extend_from_slice(&[1.0f32, 0.0, 0.0, 0.0]);
        }

        let (p_off, p_len) = push_aligned_f32s(&mut bin, &pos);
        let pos_acc = push_accessor(p_off, p_len, 5126, vert_count, "VEC3");

        let (n_off, n_len) = push_aligned_f32s(&mut bin, &norm);
        let norm_acc = push_accessor(n_off, n_len, 5126, vert_count, "VEC3");

        let (u_off, u_len) = push_aligned_f32s(&mut bin, &uv);
        let uv_acc = push_accessor(u_off, u_len, 5126, vert_count, "VEC2");

        let (j_off, j_len) = push_aligned_u8s(&mut bin, &joints_0);
        let j_acc = push_accessor(j_off, j_len, 5121, vert_count, "VEC4");

        let (w_off, w_len) = push_aligned_f32s(&mut bin, &weights_0);
        let w_acc = push_accessor(w_off, w_len, 5126, vert_count, "VEC4");

        let (i_off, i_len) = push_aligned_u16s(&mut bin, &idx);
        let idx_acc = push_accessor(i_off, i_len, 5123, idx.len(), "SCALAR");

        materials.push(json!({
            "name": format!("mat_{}", j.name),
            "pbrMetallicRoughness": {
                "baseColorFactor": j.base_color,
                "metallicFactor": 0.1,
                "roughnessFactor": 0.65,
            }
        }));

        primitives.push(json!({
            "attributes": {
                "POSITION": pos_acc,
                "NORMAL": norm_acc,
                "TEXCOORD_0": uv_acc,
                "JOINTS_0": j_acc,
                "WEIGHTS_0": w_acc,
            },
            "indices": idx_acc,
            "material": ji,
        }));
    }

    // Compute exact bind-pose world matrices and inverse bind matrices for all joints.
    let mut world_bind = Vec::with_capacity(joints.len());
    let mut ibm_floats = Vec::with_capacity(joints.len() * 16);
    for (ji, j) in joints.iter().enumerate() {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            j.rest_rotation.normalize(),
            Vec3::from_array(j.rest_translation),
        );
        let wm = match j.parent {
            Some(pi) if pi < ji => world_bind[pi] * local,
            _ => local,
        };
        world_bind.push(wm);
        ibm_floats.extend_from_slice(&wm.inverse().to_cols_array());
    }
    let (ibm_off, ibm_len) = push_aligned_f32s(&mut bin, &ibm_floats);
    let ibm_acc = push_accessor(ibm_off, ibm_len, 5126, joints.len(), "MAT4");

    // Node 0 = skinned mesh; Nodes 1..=N = skeleton joints.
    let mut children_of: Vec<Vec<usize>> = vec![Vec::new(); joints.len()];
    let mut root_joint_nodes: Vec<usize> = Vec::new();
    for (ji, j) in joints.iter().enumerate() {
        if let Some(pi) = j.parent {
            children_of[pi].push(ji + 1);
        } else {
            root_joint_nodes.push(ji + 1);
        }
    }

    let mut nodes: Vec<Value> = Vec::with_capacity(1 + joints.len());
    nodes.push(json!({
        "name": "HumanoidMesh",
        "mesh": 0,
        "skin": 0,
    }));
    for (ji, j) in joints.iter().enumerate() {
        let r = j.rest_rotation.normalize().to_array();
        let mut node = json!({
            "name": j.name,
            "translation": j.rest_translation,
            "rotation": r,
        });
        if !children_of[ji].is_empty() {
            node["children"] = json!(children_of[ji]);
        }
        nodes.push(node);
    }

    let mut scene_nodes = vec![0usize];
    scene_nodes.extend(root_joint_nodes);
    let skin_joint_nodes: Vec<usize> = (1..=joints.len()).collect();

    // Encode glTF animations.
    let mut animations_json: Vec<Value> = Vec::with_capacity(clips.len());
    for clip in clips {
        let mut samplers = Vec::with_capacity(clip.channels.len());
        let mut channels = Vec::with_capacity(clip.channels.len());
        for ch in &clip.channels {
            let (t_off, t_len) = push_aligned_f32s(&mut bin, &ch.times);
            let t_acc = push_accessor(t_off, t_len, 5126, ch.times.len(), "SCALAR");

            let (path, out_acc) = match &ch.values {
                AnimValues::Translation(vals) => {
                    let flat: Vec<f32> = vals.iter().flat_map(|v| *v).collect();
                    let (v_off, v_len) = push_aligned_f32s(&mut bin, &flat);
                    let acc = push_accessor(v_off, v_len, 5126, vals.len(), "VEC3");
                    ("translation", acc)
                }
                AnimValues::Rotation(vals) => {
                    let flat: Vec<f32> =
                        vals.iter().flat_map(|q| q.normalize().to_array()).collect();
                    let (v_off, v_len) = push_aligned_f32s(&mut bin, &flat);
                    let acc = push_accessor(v_off, v_len, 5126, vals.len(), "VEC4");
                    ("rotation", acc)
                }
            };

            let samp_idx = samplers.len();
            samplers.push(json!({
                "input": t_acc,
                "output": out_acc,
                "interpolation": "LINEAR",
            }));
            channels.push(json!({
                "sampler": samp_idx,
                "target": {
                    "node": ch.joint_idx + 1,
                    "path": path,
                },
            }));
        }
        animations_json.push(json!({
            "name": clip.name,
            "samplers": samplers,
            "channels": channels,
        }));
    }

    let mut doc = json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": scene_nodes }],
        "nodes": nodes,
        "skins": [{
            "joints": skin_joint_nodes,
            "inverseBindMatrices": ibm_acc,
        }],
        "materials": materials,
        "meshes": [{
            "name": "HumanoidLimbs",
            "primitives": primitives,
        }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": buffer_views,
        "accessors": accessors,
    });
    if !animations_json.is_empty() {
        doc["animations"] = json!(animations_json);
    }

    pack_glb(doc, &bin)
}

/// Character A (Mixamo naming): 7 articulated skinned bones (~1.78m tall) + 2 real glTF clips
/// (`walk_cycle` and `wave_hello`).
fn build_character_a_mixamo_glb() -> Vec<u8> {
    let joints = vec![
        JointDef {
            name: "mixamorig:Hips",
            parent: None,
            rest_translation: [0.0, 0.90, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.18, 0.78, -0.11],
            box_max: [0.18, 0.98, 0.11],
            base_color: [0.18, 0.35, 0.85, 1.0],
        },
        JointDef {
            name: "mixamorig:Spine",
            parent: Some(0),
            rest_translation: [0.0, 0.25, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.22, 0.98, -0.13],
            box_max: [0.22, 1.44, 0.13],
            base_color: [0.85, 0.20, 0.22, 1.0],
        },
        JointDef {
            name: "mixamorig:Head",
            parent: Some(1),
            rest_translation: [0.0, 0.35, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.14, 1.48, -0.14],
            box_max: [0.14, 1.78, 0.14],
            base_color: [0.95, 0.78, 0.62, 1.0],
        },
        JointDef {
            name: "mixamorig:LeftArm",
            parent: Some(1),
            rest_translation: [-0.30, 0.22, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.42, 0.86, -0.08],
            box_max: [-0.22, 1.40, 0.08],
            base_color: [0.18, 0.72, 0.36, 1.0],
        },
        JointDef {
            name: "mixamorig:RightArm",
            parent: Some(1),
            rest_translation: [0.30, 0.22, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [0.22, 0.86, -0.08],
            box_max: [0.42, 1.40, 0.08],
            base_color: [0.92, 0.68, 0.14, 1.0],
        },
        JointDef {
            name: "mixamorig:LeftUpLeg",
            parent: Some(0),
            rest_translation: [-0.12, -0.08, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.21, 0.00, -0.10],
            box_max: [-0.03, 0.82, 0.10],
            base_color: [0.28, 0.24, 0.62, 1.0],
        },
        JointDef {
            name: "mixamorig:RightUpLeg",
            parent: Some(0),
            rest_translation: [0.12, -0.08, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [0.03, 0.00, -0.10],
            box_max: [0.21, 0.82, 0.10],
            base_color: [0.14, 0.62, 0.68, 1.0],
        },
    ];

    let walk_times = vec![0.0, 0.25, 0.5, 0.75, 1.0];
    let walk_clip = AnimClipDef {
        name: "walk_cycle",
        channels: vec![
            // Hips vertical bob + subtle yaw twist
            AnimChannelDef {
                joint_idx: 0,
                times: walk_times.clone(),
                values: AnimValues::Translation(vec![
                    [0.0, 0.90, 0.0],
                    [0.0, 0.96, 0.0],
                    [0.0, 0.90, 0.0],
                    [0.0, 0.96, 0.0],
                    [0.0, 0.90, 0.0],
                ]),
            },
            AnimChannelDef {
                joint_idx: 0,
                times: walk_times.clone(),
                values: AnimValues::Rotation(vec![
                    Quat::from_rotation_y(-0.08),
                    Quat::IDENTITY,
                    Quat::from_rotation_y(0.08),
                    Quat::IDENTITY,
                    Quat::from_rotation_y(-0.08),
                ]),
            },
            // Spine counter-twist
            AnimChannelDef {
                joint_idx: 1,
                times: walk_times.clone(),
                values: AnimValues::Rotation(vec![
                    Quat::from_rotation_y(0.08),
                    Quat::IDENTITY,
                    Quat::from_rotation_y(-0.08),
                    Quat::IDENTITY,
                    Quat::from_rotation_y(0.08),
                ]),
            },
            // Arms swing opposite to same-side legs
            AnimChannelDef {
                joint_idx: 3,
                times: walk_times.clone(),
                values: AnimValues::Rotation(vec![
                    Quat::from_rotation_x(-0.45),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(0.45),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(-0.45),
                ]),
            },
            AnimChannelDef {
                joint_idx: 4,
                times: walk_times.clone(),
                values: AnimValues::Rotation(vec![
                    Quat::from_rotation_x(0.45),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(-0.45),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(0.45),
                ]),
            },
            // Legs swing in opposite phase
            AnimChannelDef {
                joint_idx: 5,
                times: walk_times.clone(),
                values: AnimValues::Rotation(vec![
                    Quat::from_rotation_x(0.55),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(-0.55),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(0.55),
                ]),
            },
            AnimChannelDef {
                joint_idx: 6,
                times: walk_times,
                values: AnimValues::Rotation(vec![
                    Quat::from_rotation_x(-0.55),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(0.55),
                    Quat::IDENTITY,
                    Quat::from_rotation_x(-0.55),
                ]),
            },
        ],
    };

    let wave_times = vec![0.0, 0.3, 0.6, 0.9, 1.2, 1.6];
    let wave_clip = AnimClipDef {
        name: "wave_hello",
        channels: vec![
            // Raise right arm and wave side-to-side
            AnimChannelDef {
                joint_idx: 4,
                times: wave_times.clone(),
                values: AnimValues::Rotation(vec![
                    Quat::IDENTITY,
                    Quat::from_rotation_z(1.90),
                    Quat::from_rotation_z(2.35),
                    Quat::from_rotation_z(1.75),
                    Quat::from_rotation_z(2.35),
                    Quat::IDENTITY,
                ]),
            },
            // Friendly head tilt
            AnimChannelDef {
                joint_idx: 2,
                times: wave_times.clone(),
                values: AnimValues::Rotation(vec![
                    Quat::IDENTITY,
                    Quat::from_rotation_z(-0.14),
                    Quat::from_rotation_z(-0.08),
                    Quat::from_rotation_z(-0.14),
                    Quat::from_rotation_z(-0.08),
                    Quat::IDENTITY,
                ]),
            },
            // Subtle torso lean
            AnimChannelDef {
                joint_idx: 1,
                times: wave_times,
                values: AnimValues::Rotation(vec![
                    Quat::IDENTITY,
                    Quat::from_rotation_z(-0.06),
                    Quat::from_rotation_z(-0.03),
                    Quat::from_rotation_z(-0.06),
                    Quat::from_rotation_z(-0.03),
                    Quat::IDENTITY,
                ]),
            },
        ],
    };

    build_humanoid_glb(&joints, &[walk_clip, wave_clip])
}

/// Character B (VRM naming): 7 articulated skinned bones with shorter stylized proportions (~1.36m),
/// distinct colors, and NO built-in glTF animations.
fn build_character_b_vrm_glb(right_arm_rest_rot: Quat) -> Vec<u8> {
    let joints = vec![
        JointDef {
            name: "hips",
            parent: None,
            rest_translation: [0.0, 0.60, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.16, 0.50, -0.10],
            box_max: [0.16, 0.68, 0.10],
            base_color: [0.55, 0.25, 0.78, 1.0],
        },
        JointDef {
            name: "spine",
            parent: Some(0),
            rest_translation: [0.0, 0.20, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.20, 0.68, -0.12],
            box_max: [0.20, 1.04, 0.12],
            base_color: [0.94, 0.42, 0.28, 1.0],
        },
        JointDef {
            name: "head",
            parent: Some(1),
            rest_translation: [0.0, 0.26, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.18, 1.02, -0.18],
            box_max: [0.18, 1.36, 0.18],
            base_color: [0.96, 0.90, 0.80, 1.0],
        },
        JointDef {
            name: "leftUpperArm",
            parent: Some(1),
            rest_translation: [-0.26, 0.16, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.36, 0.60, -0.07],
            box_max: [-0.20, 1.00, 0.07],
            base_color: [0.30, 0.86, 0.68, 1.0],
        },
        JointDef {
            name: "rightUpperArm",
            parent: Some(1),
            rest_translation: [0.26, 0.16, 0.0],
            rest_rotation: right_arm_rest_rot,
            box_min: [0.20, 0.60, -0.07],
            box_max: [0.36, 1.00, 0.07],
            base_color: [0.26, 0.68, 0.96, 1.0],
        },
        JointDef {
            name: "leftUpperLeg",
            parent: Some(0),
            rest_translation: [-0.11, -0.06, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.19, 0.00, -0.09],
            box_max: [-0.03, 0.54, 0.09],
            base_color: [0.22, 0.26, 0.32, 1.0],
        },
        JointDef {
            name: "rightUpperLeg",
            parent: Some(0),
            rest_translation: [0.11, -0.06, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [0.03, 0.00, -0.09],
            box_max: [0.19, 0.54, 0.09],
            base_color: [0.34, 0.38, 0.48, 1.0],
        },
    ];

    build_humanoid_glb(&joints, &[])
}

fn track_max_rotation_angle(track: &BoneTrack) -> f32 {
    track
        .keyframes
        .iter()
        .map(|kf| {
            let q = Quat::from_array(kf.rotation_quat).normalize();
            2.0 * q.w.abs().clamp(0.0, 1.0).acos()
        })
        .fold(0.0f32, f32::max)
}

fn find_clip<'a>(clips: &'a [MotionClip3D], id: &str) -> &'a MotionClip3D {
    clips.iter().find(|c| c.id == id).unwrap_or_else(|| {
        panic!(
            "expected clip '{id}', found {:?}",
            clips.iter().map(|c| &c.id).collect::<Vec<_>>()
        )
    })
}

fn find_track<'a>(clip: &'a MotionClip3D, bone_id: &str) -> &'a BoneTrack {
    clip.tracks
        .iter()
        .find(|t| t.bone_id == bone_id)
        .unwrap_or_else(|| {
            panic!(
                "expected track '{bone_id}' in clip '{}', found {:?}",
                clip.id,
                clip.tracks.iter().map(|t| &t.bone_id).collect::<Vec<_>>()
            )
        })
}

#[test]
fn test_1_bake_character_a_mixamo_auto_selects_parts_and_roundtrips_valid_vxc() {
    let mut temps = TempPaths::new();
    let char_a_glb = temps.path("t1_char_a_mixamo.glb");
    let out_pack = temps.path("t1_char_a.vxpack");
    let out_scene = temps.path("t1_char_a.vxc");

    fs::write(&char_a_glb, build_character_a_mixamo_glb()).expect("write Character A GLB");

    let report = bake_mesh_file_with_anim_options(
        &char_a_glb,
        &out_pack,
        Some(&out_scene),
        "char_a_mixamo",
        48,
        &BakeAnimOptions {
            mode: BakeAnimMode::Auto,
            ..Default::default()
        },
    )
    .expect("bake Character A in Auto mode");

    assert!(report.active_voxels > 0, "baked voxels must be non-empty");
    assert!(report.occupied_blocks > 0);

    let limits = VoxletLimits::default();
    let pack_bytes = fs::read(&out_pack).expect("read Character A .vxpack");
    let pack = VoxletAssetPack::decode_vxpack(&pack_bytes, &limits).expect("decode .vxpack");
    let pack_val = validate_asset_pack(&pack, &limits);
    assert!(
        pack_val.is_valid(),
        "Character A pack validation errors: {:?}",
        pack_val.errors
    );

    let scene_bytes = fs::read(&out_scene).expect("read Character A .vxc");
    let bundle = VoxletWorldBundle::decode_vxc(&scene_bytes, &limits).expect("decode .vxc");
    let val = validate_world_bundle(&bundle, &limits);
    assert!(
        val.is_valid(),
        "Character A bundle validation errors: {:?}",
        val.errors
    );

    // Must automatically select Parts mode: >= 5 (all 7 limbs) distinct sparse voxel bricks.
    assert!(
        bundle.bricks.len() >= 5,
        "expected >= 5 distinct limb bricks in Parts mode, got {}",
        bundle.bricks.len()
    );
    assert_eq!(bundle.bricks.len(), 7);
    for brick in &bundle.bricks {
        let sparse = brick.frames[0]
            .sparse_surface
            .as_ref()
            .expect("each limb brick must carry a SparseSurfaceVolume");
        assert!(
            !sparse.blocks.is_empty(),
            "brick '{}' must have occupied sparse blocks",
            brick.id
        );
    }

    assert_eq!(bundle.rigs.len(), 1);
    let rig = &bundle.rigs[0];
    assert_eq!(rig.bones.len(), 7);
    let bone_ids: Vec<&str> = rig.bones.iter().map(|b| b.id.as_str()).collect();
    assert!(bone_ids.contains(&"mixamorig:Hips"));
    assert!(bone_ids.contains(&"mixamorig:RightArm"));
    assert!(bone_ids.contains(&"mixamorig:LeftUpLeg"));

    let walk = find_clip(&rig.clips, "walk_cycle");
    assert_eq!(walk.mode, LoopMode::Loop);
    assert_eq!(walk.duration_ms, 1000);
    assert!(track_max_rotation_angle(find_track(walk, "mixamorig:LeftUpLeg")) > 0.45);
    assert!(track_max_rotation_angle(find_track(walk, "mixamorig:RightUpLeg")) > 0.45);
    assert!(track_max_rotation_angle(find_track(walk, "mixamorig:LeftArm")) > 0.35);
    assert!(track_max_rotation_angle(find_track(walk, "mixamorig:RightArm")) > 0.35);

    let wave = find_clip(&rig.clips, "wave_hello");
    assert_eq!(wave.mode, LoopMode::Loop);
    assert_eq!(wave.duration_ms, 1600);
    assert!(track_max_rotation_angle(find_track(wave, "mixamorig:RightArm")) > 1.5);

    // Verify clean binary `.vxc` roundtrip.
    let reencoded = bundle.encode_vxc().expect("re-encode .vxc");
    let roundtripped =
        VoxletWorldBundle::decode_vxc(&reencoded, &limits).expect("decode roundtripped .vxc");
    assert_eq!(roundtripped.bricks.len(), bundle.bricks.len());
    assert_eq!(roundtripped.rigs[0].bones.len(), 7);
    assert_eq!(roundtripped.rigs[0].clips.len(), 2);
}

#[test]
fn test_2_bake_character_b_vrm_retargets_external_mixamo_clips_and_validates() {
    let mut temps = TempPaths::new();
    let char_a_glb = temps.path("t2_char_a_mixamo.glb");
    let char_b_glb = temps.path("t2_char_b_vrm.glb");
    let out_pack = temps.path("t2_char_b.vxpack");
    let out_scene = temps.path("t2_char_b.vxc");

    fs::write(&char_a_glb, build_character_a_mixamo_glb()).expect("write Character A GLB");
    fs::write(&char_b_glb, build_character_b_vrm_glb(Quat::IDENTITY))
        .expect("write Character B GLB");

    // Confirm Character B genuinely has 7 skinned joints and zero built-in animations.
    let loaded_b = load_animated_glb_file(&char_b_glb).expect("load Character B");
    assert_eq!(loaded_b.joints.len(), 7);
    assert!(loaded_b.animations.is_empty());

    // Bake Character B in Auto mode with external retarget_clip_paths pointing at Character A.
    let report = bake_mesh_file_with_anim_options(
        &char_b_glb,
        &out_pack,
        Some(&out_scene),
        "char_b_vrm",
        48,
        &BakeAnimOptions {
            mode: BakeAnimMode::Auto,
            bake_fps: 12.0,
            retarget_presets: false,
            retarget_clip_paths: vec![char_a_glb.clone()],
            attach_modular_sockets: false,
            ..BakeAnimOptions::default()
        },
    )
    .expect("bake Character B with external retarget clips");

    assert!(report.active_voxels > 0);

    let limits = VoxletLimits::default();
    let pack_bytes = fs::read(&out_pack).expect("read Character B .vxpack");
    let pack = VoxletAssetPack::decode_vxpack(&pack_bytes, &limits).expect("decode .vxpack");
    let pack_val = validate_asset_pack(&pack, &limits);
    assert!(
        pack_val.is_valid(),
        "Character B pack validation errors: {:?}",
        pack_val.errors
    );

    let scene_bytes = fs::read(&out_scene).expect("read Character B .vxc");
    let bundle = VoxletWorldBundle::decode_vxc(&scene_bytes, &limits).expect("decode .vxc");
    let val = validate_world_bundle(&bundle, &limits);
    assert!(
        val.is_valid(),
        "Character B bundle validation errors: {:?}",
        val.errors
    );

    // Must enter Parts mode (NOT Static!) despite Character B having no built-in clips.
    assert_eq!(bundle.bricks.len(), 7);
    assert_eq!(bundle.rigs.len(), 1);
    let rig = &bundle.rigs[0];
    assert_eq!(rig.bones.len(), 7);
    let vrm_bones: Vec<&str> = rig.bones.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(
        vrm_bones,
        vec![
            "hips",
            "spine",
            "head",
            "leftUpperArm",
            "rightUpperArm",
            "leftUpperLeg",
            "rightUpperLeg",
        ]
    );

    // Verify retargeted `walk_cycle` targets Character B's VRM bone names with real keyframes.
    let walk = find_clip(&rig.clips, "walk_cycle");
    assert_eq!(walk.mode, LoopMode::Loop);
    assert_eq!(walk.duration_ms, 1000);
    assert!(
        walk.tracks
            .iter()
            .all(|t| !t.bone_id.starts_with("mixamorig:")),
        "retargeted tracks must target VRM bone IDs, not Mixamo IDs"
    );

    let hips_track = find_track(walk, "hips");
    let max_hips_bob_z = hips_track
        .keyframes
        .iter()
        .map(|kf| kf.translation[2])
        .fold(0.0f32, f32::max);
    assert!(
        max_hips_bob_z > 0.5,
        "expected proportionally scaled positive Z hip bob in voxel units, got {max_hips_bob_z}"
    );

    let left_leg = find_track(walk, "leftUpperLeg");
    let right_leg = find_track(walk, "rightUpperLeg");
    let left_arm = find_track(walk, "leftUpperArm");
    let right_arm = find_track(walk, "rightUpperArm");
    assert!(track_max_rotation_angle(left_leg) > 0.45);
    assert!(track_max_rotation_angle(right_leg) > 0.45);
    assert!(track_max_rotation_angle(left_arm) > 0.35);
    assert!(track_max_rotation_angle(right_arm) > 0.35);

    // At t=0.0, left leg and right leg must swing in opposite X-axis phase.
    let ql0 = Quat::from_array(left_leg.keyframes[0].rotation_quat).normalize();
    let qr0 = Quat::from_array(right_leg.keyframes[0].rotation_quat).normalize();
    assert!(
        (ql0.x * ql0.w) * (qr0.x * qr0.w) < 0.0,
        "expected opposite-phase leg swing at t=0: left={ql0:?}, right={qr0:?}"
    );

    // Verify retargeted `wave_hello` targets `rightUpperArm`, `head`, and `spine`.
    let wave = find_clip(&rig.clips, "wave_hello");
    assert_eq!(wave.mode, LoopMode::Loop);
    assert_eq!(wave.duration_ms, 1600);
    let right_arm_wave = find_track(wave, "rightUpperArm");
    assert!(
        track_max_rotation_angle(right_arm_wave) > 1.5,
        "expected large arm-raising wave rotation on VRM rightUpperArm"
    );
    assert!(track_max_rotation_angle(find_track(wave, "head")) > 0.08);
    assert!(track_max_rotation_angle(find_track(wave, "spine")) > 0.04);
}

#[test]
fn test_3_retarget_handles_non_identity_rest_pose_prefix_and_deduplication() {
    let mut temps = TempPaths::new();
    let char_a_glb = temps.path("t3_char_a.glb");
    let char_b_glb = temps.path("t3_char_b_posed.glb");

    fs::write(&char_a_glb, build_character_a_mixamo_glb()).expect("write Character A GLB");
    let posed_arm_rest = Quat::from_rotation_x(0.45).normalize();
    fs::write(&char_b_glb, build_character_b_vrm_glb(posed_arm_rest))
        .expect("write posed Character B GLB");

    let source_a = load_animated_glb_file(&char_a_glb).expect("load Character A");
    let target_b = load_animated_glb_file(&char_b_glb).expect("load Character B");
    let (_bricks, mut rig_b, _rep) = bake_animated_glb_parts(&target_b, "posed_b", 32);

    // 1. Prefix support
    let prefixed = retarget_glb_animations_to_rig(&source_a, &rig_b, Some("mixamo"));
    let prefixed_ids: Vec<&str> = prefixed.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(prefixed_ids, vec!["mixamo_walk_cycle", "mixamo_wave_hello"]);

    // 2. Non-identity rest pose preservation:
    // In `wave_hello`, t=0 is the exact source rest pose -> retargeted delta MUST be identity
    // so runtime `target_rest * dq == target_rest` (no double-applied rest rotation).
    let wave = find_clip(&prefixed, "mixamo_wave_hello");
    let arm_track = find_track(wave, "rightUpperArm");
    let dq_rest = Quat::from_array(arm_track.keyframes[0].rotation_quat).normalize();
    assert!(
        dq_rest.dot(Quat::IDENTITY).abs() > 0.9999,
        "at source rest pose, retargeted delta must be identity, got {dq_rest:?}"
    );
    // At peak wave (t=0.6 / 1.6 = 0.375), verify world-space delta matches glTF Z(+2.35) -> Voxlet -Y(+2.35).
    let target_arm_rest = Quat::from_array(
        rig_b
            .bones
            .iter()
            .find(|b| b.id == "rightUpperArm")
            .unwrap()
            .rest_rotation_quat,
    )
    .normalize();
    let expected_delta_world = Quat::from_rotation_y(-2.35).normalize();
    let peak_kf = &arm_track.keyframes[2];
    let dq_peak = Quat::from_array(peak_kf.rotation_quat).normalize();
    let actual_world = (target_arm_rest * dq_peak).normalize();
    let expected_world = (expected_delta_world * target_arm_rest).normalize();
    assert!(
        actual_world.dot(expected_world).abs() > 0.999,
        "world-space wave rotation mismatch: actual={actual_world:?}, expected={expected_world:?}"
    );

    // 3. Deduplication against existing clips on `target_rig`.
    let first_pass = retarget_glb_animations_to_rig(&source_a, &rig_b, None);
    rig_b.clips.extend(first_pass);
    let second_pass = retarget_glb_animations_to_rig(&source_a, &rig_b, None);
    let second_ids: Vec<&str> = second_pass.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(second_ids, vec!["walk_cycle_2", "wave_hello_2"]);
}

#[test]
fn test_4_retarget_skips_tpose_and_bindpose_unless_sole_clip() {
    let mut temps = TempPaths::new();
    let char_a_glb = temps.path("t4_char_a.glb");
    let char_b_glb = temps.path("t4_char_b.glb");

    fs::write(&char_a_glb, build_character_a_mixamo_glb()).expect("write Character A GLB");
    fs::write(&char_b_glb, build_character_b_vrm_glb(Quat::IDENTITY))
        .expect("write Character B GLB");

    let mut source_a = load_animated_glb_file(&char_a_glb).expect("load Character A");
    let target_b = load_animated_glb_file(&char_b_glb).expect("load Character B");
    let (_bricks, rig_b, _rep) = bake_animated_glb_parts(&target_b, "tpose_target", 32);

    // Rename clip 0 to "TPose" while clip 1 remains "Wave Hello": TPose must be skipped.
    source_a.animations[0].name = "TPose".into();
    let multi = retarget_glb_animations_to_rig(&source_a, &rig_b, None);
    let multi_ids: Vec<&str> = multi.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(multi_ids, vec!["wave_hello"]);

    // Also test "bind_pose" alongside another clip.
    source_a.animations[0].name = "Bind_Pose".into();
    let multi_bind = retarget_glb_animations_to_rig(&source_a, &rig_b, None);
    let multi_bind_ids: Vec<&str> = multi_bind.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(multi_bind_ids, vec!["wave_hello"]);

    // When "TPose" is the ONLY clip in the file, it MUST be preserved.
    source_a.animations.truncate(1);
    source_a.animations[0].name = "T_Pose".into();
    let sole = retarget_glb_animations_to_rig(&source_a, &rig_b, None);
    let sole_ids: Vec<&str> = sole.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(sole_ids, vec!["t_pose"]);
}

#[test]
fn test_5_bake_mesh_attach_modular_sockets_is_opt_in_and_strict_spatial_valid() {
    use voxlet_compiler::validate_world_spatial;

    let mut temps = TempPaths::new();
    let char_b_glb = temps.path("t5_char_b_vrm.glb");
    let out_pack = temps.path("t5_sockets.vxpack");
    let out_scene = temps.path("t5_sockets.vxc");

    fs::write(&char_b_glb, build_character_b_vrm_glb(Quat::IDENTITY))
        .expect("write Character B GLB");

    bake_mesh_file_with_anim_options(
        &char_b_glb,
        &out_pack,
        Some(&out_scene),
        "char_b_modular",
        48,
        &BakeAnimOptions {
            mode: BakeAnimMode::Auto,
            attach_modular_sockets: true,
            ..Default::default()
        },
    )
    .expect("bake Character B with --attach-modular-sockets");

    let limits = VoxletLimits::default();
    let pack =
        VoxletAssetPack::decode_vxpack(&fs::read(&out_pack).unwrap(), &limits).expect("vxpack");
    let bundle =
        VoxletWorldBundle::decode_vxc(&fs::read(&out_scene).unwrap(), &limits).expect("vxc");

    let pack_val = validate_asset_pack(&pack, &limits);
    assert!(pack_val.is_valid(), "pack errors: {:?}", pack_val.errors);
    let bundle_val = validate_world_bundle(&bundle, &limits);
    assert!(
        bundle_val.is_valid(),
        "bundle errors: {:?}",
        bundle_val.errors
    );
    let spatial_val = validate_world_spatial(&bundle, true);
    assert!(
        spatial_val.is_valid(),
        "strict spatial errors: {:?}",
        spatial_val.errors
    );

    // Character B has 7 limb bricks + 6 procedural modular socket bricks = 13 bricks.
    assert_eq!(pack.bricks.len(), 13);
    assert_eq!(bundle.bricks.len(), 13);
    let rig = &bundle.rigs[0];
    let socket_ids: Vec<&str> = rig.sockets.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(socket_ids, vec!["head_top", "hand_r", "back"]);
    assert!(rig.sockets.iter().all(|s| s.default_part_id.is_none()));
}

#[test]
fn test_6_retarget_aligns_180_deg_facing_yaw_mismatch() {
    let mut temps = TempPaths::new();
    let char_a_glb = temps.path("t6_char_a.glb");
    let char_b_glb = temps.path("t6_char_b_180.glb");

    fs::write(&char_a_glb, build_character_a_mixamo_glb()).expect("write Character A");
    fs::write(
        &char_b_glb,
        build_character_b_vrm_glb(Quat::from_rotation_y(std::f32::consts::PI)),
    )
    .expect("write 180-deg rotated Character B");

    let source_a = load_animated_glb_file(&char_a_glb).expect("load A");
    let target_b = load_animated_glb_file(&char_b_glb).expect("load B");
    let (_bricks, rig_b, _rep) = bake_animated_glb_parts(&target_b, "yaw_target", 32);

    let clips = retarget_glb_animations_to_rig(&source_a, &rig_b, None);
    let walk = find_clip(&clips, "walk_cycle");
    let left_leg = find_track(walk, "leftUpperLeg");
    let right_leg = find_track(walk, "rightUpperLeg");
    let ql0 = Quat::from_array(left_leg.keyframes[0].rotation_quat).normalize();
    let qr0 = Quat::from_array(right_leg.keyframes[0].rotation_quat).normalize();
    // Even with a 180-degree facing yaw mismatch, opposite-phase leg swing and full angle survive.
    assert!(track_max_rotation_angle(left_leg) > 0.45);
    assert!(track_max_rotation_angle(right_leg) > 0.45);
    assert!(
        (ql0.x * ql0.w) * (qr0.x * qr0.w) < 0.0,
        "expected opposite-phase leg swing after 180-deg yaw align: left={ql0:?}, right={qr0:?}"
    );
}

#[test]
fn test_7_fast_impulse_247_to_253_ms_and_over_40_keys_are_preserved() {
    let mut temps = TempPaths::new();
    let glb_path = temps.path("t7_fast_impulse.glb");

    // 45 keys over 1.0s with a rapid hand lift strictly during 247..=253 ms.
    let mut times = Vec::new();
    let mut rots = Vec::new();
    for i in 0..=40 {
        if i == 10 {
            continue;
        } // the impulse owns the 250ms key
        let t = i as f32 / 40.0;
        times.push(t);
        rots.push(Quat::IDENTITY);
    }
    for (t, ang_deg) in [
        (0.246, 0.0f32),
        (0.247, 35.0),
        (0.250, 70.0),
        (0.253, 35.0),
        (0.254, 0.0),
    ] {
        times.push(t);
        rots.push(Quat::from_rotation_x(ang_deg.to_radians()));
    }
    let mut pairs: Vec<(f32, Quat)> = times.into_iter().zip(rots).collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    pairs.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-5);
    assert!(pairs.len() > 40);
    let sorted_times: Vec<f32> = pairs.iter().map(|p| p.0).collect();
    let sorted_rots: Vec<Quat> = pairs.iter().map(|p| p.1).collect();

    let glb = build_humanoid_glb(
        &[JointDef {
            name: "RightArm",
            parent: None,
            rest_translation: [0.0, 1.0, 0.0],
            rest_rotation: Quat::IDENTITY,
            box_min: [-0.1, -0.1, -0.1],
            box_max: [0.1, 0.1, 0.1],
            base_color: [0.8, 0.4, 0.2, 1.0],
        }],
        &[AnimClipDef {
            name: "fast_lift",
            channels: vec![AnimChannelDef {
                joint_idx: 0,
                times: sorted_times,
                values: AnimValues::Rotation(sorted_rots),
            }],
        }],
    );
    fs::write(&glb_path, glb).expect("write fast impulse GLB");
    let loaded = load_animated_glb_file(&glb_path).expect("load GLB");
    let (_bricks, rig, report) = bake_animated_glb_parts(&loaded, "impulse", 32);
    let clip = find_clip(&rig.clips, "fast_lift");
    let track = find_track(clip, "RightArm");
    assert!(
        track.keyframes.len() > 32,
        "expected per-bone adaptive sampling to keep >32 keys, got {}",
        track.keyframes.len()
    );
    let peak = track
        .keyframes
        .iter()
        .find(|k| (k.t - 0.250).abs() < 0.002)
        .expect("250 ms peak key must be preserved");
    let angle_deg = (2.0
        * Quat::from_array(peak.rotation_quat)
            .normalize()
            .w
            .abs()
            .clamp(0.0, 1.0)
            .acos())
    .to_degrees();
    assert!(
        angle_deg > 60.0,
        "expected >=60 deg peak at 250ms, got {angle_deg}"
    );
    use voxlet_compiler::pipelines::mesh::{
        bake_animated_glb_to_surfel, classify_editable_glb_at, retarget_with_report,
        AnimImportReport, EditableImportClassification,
    };
    let (_, _, surface, surface_report) =
        bake_animated_glb_to_surfel(&loaded, "surface", 32, Some(512), false);
    let mut retarget_report = AnimImportReport::default();
    let retargeted = retarget_with_report(&loaded, &rig, Some("target"), &mut retarget_report);
    let check = |clip: &MotionClip3D, report: &AnimImportReport| {
        let sampling = &report.clips[0];
        assert!(sampling.within_tolerance, "{sampling:?}");
        assert!(sampling.probe_count >= 89 && sampling.source_keys >= 45);
        let decoded = voxlet_format::chunks::roundtrip_rig_clip(clip).unwrap();
        let track = find_track(&decoded, "RightArm");
        for (time, expected) in [
            (246., 0.),
            (247., 35.),
            (248.5, 52.5),
            (250., 70.),
            (251.5, 52.5),
            (253., 35.),
            (254., 0.),
        ] {
            let t = time / 1000.;
            let i = track.keyframes.partition_point(|k| k.t < t);
            let (a, b) = (&track.keyframes[i - 1], &track.keyframes[i]);
            let q = Quat::from_array(a.rotation_quat)
                .slerp(Quat::from_array(b.rotation_quat), (t - a.t) / (b.t - a.t));
            let angle = (2. * q.xyz().length().atan2(q.w.abs())).to_degrees();
            assert!(
                (angle - expected).abs() < 0.35,
                "{} at {time}ms: {angle}",
                clip.id
            );
        }
        assert_eq!(decoded.mode, LoopMode::Loop);
    };
    check(clip, report.anim_report.as_ref().unwrap());
    check(
        &surface.clips[0],
        surface_report.anim_report.as_ref().unwrap(),
    );
    check(&retargeted[0], &retarget_report);
    let editable = classify_editable_glb_at("editable", &loaded, 0.5, 32, Some(512));
    let EditableImportClassification::Editable {
        document,
        provenance,
    } = editable
    else {
        panic!("expected editable impulse: {editable:?}")
    };
    assert!(provenance
        .samples
        .iter()
        .all(|s| s.tri.node_idx != usize::MAX));
    let product = document.encode("solid").unwrap().decode().unwrap();
    check(
        find_clip(&product.bundle.rigs[0].clips, "fast_lift"),
        surface_report.anim_report.as_ref().unwrap(),
    );
}
