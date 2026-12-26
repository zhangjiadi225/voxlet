use std::collections::{HashMap, HashSet};
use std::path::Path;

use glam::{Quat, Vec3};
use voxlet_format::{
    BoneKeyframe, BoneTrack, EasingKind, LoopMode, MotionClip3D, RigBoneSpec, RigTemplate,
};

use super::anim::{
    bbox_of_tris, collect_bone_candidate_times, compute_joint_world_mats, is_clip_loop_seamless,
    sample_joint_locals, sanitize_clip_id,
};
use super::glb::load_animated_glb_file;
use super::types::{AnimImportReport, GlbAnimInterpolation, LoadedAnimatedGlb};
use crate::pack::CompileError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CanonicalBone {
    Hips,
    Spine,
    Chest,
    Head,
    LeftUpperArm,
    RightUpperArm,
    LeftLowerArm,
    RightLowerArm,
    LeftUpperLeg,
    RightUpperLeg,
    LeftLowerLeg,
    RightLowerLeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoneSide {
    Center,
    Left,
    Right,
}

fn strip_known_prefixes(lower: &str) -> &str {
    let mut s = lower;
    // Strip Mixamo namespace prefix (e.g. "mixamorig:", "mixamorig1:", "mixamorig_")
    if let Some(rest) = s.strip_prefix("mixamorig") {
        let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if let Some(after) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('_')) {
            s = after;
        }
    }
    for prefix in [
        "armature|",
        "root|",
        "def-",
        "def_",
        "org-",
        "org_",
        "mch-",
        "mch_",
        "j_bip_",
        "bip001_",
        "bip01_",
        "bip_",
    ] {
        if let Some(after) = s.strip_prefix(prefix) {
            s = after;
        }
    }
    s
}

fn detect_side_and_core(s: &str) -> (BoneSide, String) {
    let mut side = BoneSide::Center;
    let mut core = s;

    // Leading side markers (e.g. "left_upper_arm", "l_upperarm", "leftupperarm", "l_upper_arm")
    for (pat, st) in [
        ("left_", BoneSide::Left),
        ("left.", BoneSide::Left),
        ("left-", BoneSide::Left),
        ("right_", BoneSide::Right),
        ("right.", BoneSide::Right),
        ("right-", BoneSide::Right),
        ("l_", BoneSide::Left),
        ("r_", BoneSide::Right),
        ("c_", BoneSide::Center),
    ] {
        if let Some(rest) = core.strip_prefix(pat) {
            side = st;
            core = rest;
            break;
        }
    }

    if side == BoneSide::Center {
        if let Some(rest) = core.strip_prefix("left") {
            side = BoneSide::Left;
            core = rest;
        } else if let Some(rest) = core.strip_prefix("right") {
            side = BoneSide::Right;
            core = rest;
        }
    }

    // Trailing side markers (Blender Rigify ".L"/".R", "_L"/"_R", "-L"/"-R")
    if side == BoneSide::Center {
        for (pat, st) in [
            (".l", BoneSide::Left),
            ("_l", BoneSide::Left),
            ("-l", BoneSide::Left),
            (".left", BoneSide::Left),
            ("_left", BoneSide::Left),
            (".r", BoneSide::Right),
            ("_r", BoneSide::Right),
            ("-r", BoneSide::Right),
            (".right", BoneSide::Right),
            ("_right", BoneSide::Right),
        ] {
            if let Some(rest) = core.strip_suffix(pat) {
                side = st;
                core = rest;
                break;
            }
        }
    }

    let normalized: String = core
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
        .collect();
    (side, normalized)
}

/// Classifies humanoid bone names following **VRM**, **Mixamo (`mixamorig:*`)**, and
/// **Blender Rigify** conventions (case-insensitive, stripping common prefixes).
pub fn classify_humanoid_bone(name: &str) -> Option<CanonicalBone> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let stripped = strip_known_prefixes(&lower);
    let (side, core) = detect_side_and_core(stripped);

    match (side, core.as_str()) {
        // Center axial bones
        (BoneSide::Center, "hips" | "hip" | "pelvis") => Some(CanonicalBone::Hips),
        (BoneSide::Center, "spine" | "spine.001" | "spine1") => Some(CanonicalBone::Spine),
        (
            BoneSide::Center,
            "chest" | "upperchest" | "spine.002" | "spine.003" | "spine2" | "spine3",
        ) => Some(CanonicalBone::Chest),
        (BoneSide::Center, "head") => Some(CanonicalBone::Head),

        // Arms (handle VRM UpperArm/LowerArm, Mixamo Arm/ForeArm, Rigify upper_arm/forearm)
        (BoneSide::Left, "upperarm" | "arm" | "shoulderarm") => Some(CanonicalBone::LeftUpperArm),
        (BoneSide::Right, "upperarm" | "arm" | "shoulderarm") => Some(CanonicalBone::RightUpperArm),
        (BoneSide::Left, "lowerarm" | "forearm" | "elbow") => Some(CanonicalBone::LeftLowerArm),
        (BoneSide::Right, "lowerarm" | "forearm" | "elbow") => Some(CanonicalBone::RightLowerArm),

        // Legs (handle VRM UpperLeg/LowerLeg, Mixamo UpLeg/Leg, Rigify thigh/shin)
        (BoneSide::Left, "upperleg" | "upleg" | "thigh") => Some(CanonicalBone::LeftUpperLeg),
        (BoneSide::Right, "upperleg" | "upleg" | "thigh") => Some(CanonicalBone::RightUpperLeg),
        (BoneSide::Left, "lowerleg" | "leg" | "shin" | "calf") => Some(CanonicalBone::LeftLowerLeg),
        (BoneSide::Right, "lowerleg" | "leg" | "shin" | "calf") => {
            Some(CanonicalBone::RightLowerLeg)
        }

        _ => None,
    }
}

/// Returns `true` when `name` classifies as a humanoid right hand / wrist bone.
pub(crate) fn is_right_hand_bone(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let stripped = strip_known_prefixes(&lower);
    let (side, core) = detect_side_and_core(stripped);
    side == BoneSide::Right && matches!(core.as_str(), "hand" | "wrist" | "palm")
}

/// Returns `true` when `name` classifies as a torso / upper-body axial bone.
pub(crate) fn is_torso_bone(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let stripped = strip_known_prefixes(&lower);
    let (side, core) = detect_side_and_core(stripped);
    side == BoneSide::Center && matches!(core.as_str(), "torso" | "upperbody" | "body")
}

fn is_bind_or_tpose_clip_id(sanitized_id: &str) -> bool {
    matches!(
        sanitized_id,
        "tpose" | "t_pose" | "t-pose" | "bindpose" | "bind_pose" | "bind-pose"
    )
}

#[inline]
fn q_euler(x: f32, y: f32, z: f32) -> [f32; 4] {
    Quat::from_euler(glam::EulerRot::XYZ, x, y, z)
        .normalize()
        .to_array()
}

fn push_track(
    tracks: &mut Vec<BoneTrack>,
    bone_map: &HashMap<CanonicalBone, &str>,
    bone: CanonicalBone,
    keyframes: Vec<BoneKeyframe>,
) {
    if let Some(&bone_id) = bone_map.get(&bone) {
        tracks.push(BoneTrack {
            bone_id: bone_id.to_string(),
            keyframes,
        });
    }
}

fn rot_kf(t: f32, x: f32, y: f32, z: f32) -> BoneKeyframe {
    BoneKeyframe {
        t,
        rotation_quat: q_euler(x, y, z),
        easing: EasingKind::EaseInOutSine,
        ..Default::default()
    }
}

fn tr_kf(t: f32, tx: f32, ty: f32, tz: f32, rx: f32, ry: f32, rz: f32) -> BoneKeyframe {
    BoneKeyframe {
        t,
        translation: [tx, ty, tz],
        rotation_quat: q_euler(rx, ry, rz),
        easing: EasingKind::EaseInOutSine,
        ..Default::default()
    }
}

/// Generates loop-seamless procedural humanoid clips (`idle`, `walk`, `wave`, `jump`, `dance`,
/// `coding`) mapped strictly onto recognizable canonical bones present in `rig_bones`.
/// Returns an empty `Vec` if no canonical humanoid bones exist.
pub fn generate_retargeted_humanoid_clips(rig_bones: &[RigBoneSpec]) -> Vec<MotionClip3D> {
    let mut bone_map: HashMap<CanonicalBone, &str> = HashMap::new();
    for bone in rig_bones {
        if let Some(canon) = classify_humanoid_bone(&bone.id) {
            bone_map.entry(canon).or_insert(bone.id.as_str());
        }
    }
    if bone_map.is_empty() {
        return Vec::new();
    }

    let mut clips = Vec::with_capacity(6);

    // 1. idle
    {
        let mut tracks = Vec::new();
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Hips,
            vec![
                tr_kf(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                tr_kf(0.5, 0.0, 0.0, 0.2, 0.02, 0.0, 0.0),
                tr_kf(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Spine,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, 0.04, 0.0, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Chest,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, -0.05, 0.0, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Head,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, 0.03, 0.04, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftUpperArm,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, 0.0, -0.06, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperArm,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, 0.0, 0.06, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        clips.push(MotionClip3D {
            id: "idle".into(),
            duration_ms: 3200,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks,
        });
    }

    // 2. walk
    {
        let mut tracks = Vec::new();
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Hips,
            vec![
                tr_kf(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.06),
                tr_kf(0.25, 0.0, 0.0, 0.22, 0.0, 0.0, 0.0),
                tr_kf(0.5, 0.0, 0.0, 0.0, 0.0, 0.0, -0.06),
                tr_kf(0.75, 0.0, 0.0, 0.22, 0.0, 0.0, 0.0),
                tr_kf(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.06),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Spine,
            vec![
                rot_kf(0.0, 0.04, 0.0, -0.08),
                rot_kf(0.5, 0.04, 0.0, 0.08),
                rot_kf(1.0, 0.04, 0.0, -0.08),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftUpperLeg,
            vec![
                rot_kf(0.0, 0.42, 0.0, 0.0),
                rot_kf(0.5, -0.42, 0.0, 0.0),
                rot_kf(1.0, 0.42, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperLeg,
            vec![
                rot_kf(0.0, -0.42, 0.0, 0.0),
                rot_kf(0.5, 0.42, 0.0, 0.0),
                rot_kf(1.0, -0.42, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftLowerLeg,
            vec![
                rot_kf(0.0, 0.05, 0.0, 0.0),
                rot_kf(0.25, 0.45, 0.0, 0.0),
                rot_kf(0.5, 0.15, 0.0, 0.0),
                rot_kf(0.75, 0.05, 0.0, 0.0),
                rot_kf(1.0, 0.05, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightLowerLeg,
            vec![
                rot_kf(0.0, 0.15, 0.0, 0.0),
                rot_kf(0.25, 0.05, 0.0, 0.0),
                rot_kf(0.5, 0.05, 0.0, 0.0),
                rot_kf(0.75, 0.45, 0.0, 0.0),
                rot_kf(1.0, 0.15, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftUpperArm,
            vec![
                rot_kf(0.0, -0.35, 0.0, 0.0),
                rot_kf(0.5, 0.35, 0.0, 0.0),
                rot_kf(1.0, -0.35, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperArm,
            vec![
                rot_kf(0.0, 0.35, 0.0, 0.0),
                rot_kf(0.5, -0.35, 0.0, 0.0),
                rot_kf(1.0, 0.35, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftLowerArm,
            vec![
                rot_kf(0.0, -0.25, 0.0, 0.0),
                rot_kf(0.5, -0.45, 0.0, 0.0),
                rot_kf(1.0, -0.25, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightLowerArm,
            vec![
                rot_kf(0.0, -0.45, 0.0, 0.0),
                rot_kf(0.5, -0.25, 0.0, 0.0),
                rot_kf(1.0, -0.45, 0.0, 0.0),
            ],
        );
        clips.push(MotionClip3D {
            id: "walk".into(),
            duration_ms: 1000,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks,
        });
    }

    // 3. wave
    {
        let mut tracks = Vec::new();
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Chest,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, 0.0, -0.06, 0.05),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Head,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, -0.04, 0.08, -0.05),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperArm,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.2, 0.0, -1.25, 0.0),
                rot_kf(0.8, 0.0, -1.25, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightLowerArm,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.25, 0.0, -0.35, 0.0),
                rot_kf(0.42, 0.0, 0.35, 0.0),
                rot_kf(0.58, 0.0, -0.35, 0.0),
                rot_kf(0.75, 0.0, 0.35, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        clips.push(MotionClip3D {
            id: "wave".into(),
            duration_ms: 2000,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks,
        });
    }

    // 4. jump
    {
        let mut tracks = Vec::new();
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Hips,
            vec![
                tr_kf(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                tr_kf(0.2, 0.0, 0.0, -0.22, 0.14, 0.0, 0.0),
                tr_kf(0.5, 0.0, 0.0, 0.24, -0.06, 0.0, 0.0),
                tr_kf(0.8, 0.0, 0.0, -0.16, 0.12, 0.0, 0.0),
                tr_kf(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftUpperLeg,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.2, -0.35, 0.0, 0.0),
                rot_kf(0.5, -0.55, 0.0, 0.0),
                rot_kf(0.8, -0.25, 0.0, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperLeg,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.2, -0.35, 0.0, 0.0),
                rot_kf(0.5, -0.55, 0.0, 0.0),
                rot_kf(0.8, -0.25, 0.0, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftLowerLeg,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.2, 0.55, 0.0, 0.0),
                rot_kf(0.5, 0.72, 0.0, 0.0),
                rot_kf(0.8, 0.42, 0.0, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightLowerLeg,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.2, 0.55, 0.0, 0.0),
                rot_kf(0.5, 0.72, 0.0, 0.0),
                rot_kf(0.8, 0.42, 0.0, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftUpperArm,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, -0.65, -0.45, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperArm,
            vec![
                rot_kf(0.0, 0.0, 0.0, 0.0),
                rot_kf(0.5, -0.65, 0.45, 0.0),
                rot_kf(1.0, 0.0, 0.0, 0.0),
            ],
        );
        clips.push(MotionClip3D {
            id: "jump".into(),
            duration_ms: 1400,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks,
        });
    }

    // 5. dance
    {
        let mut tracks = Vec::new();
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Hips,
            vec![
                tr_kf(0.0, 0.0, 0.0, 0.0, 0.0, -0.08, 0.14),
                tr_kf(0.25, 0.0, 0.0, -0.18, 0.05, 0.0, 0.0),
                tr_kf(0.5, 0.0, 0.0, 0.0, 0.0, 0.08, -0.14),
                tr_kf(0.75, 0.0, 0.0, -0.18, 0.05, 0.0, 0.0),
                tr_kf(1.0, 0.0, 0.0, 0.0, 0.0, -0.08, 0.14),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Chest,
            vec![
                rot_kf(0.0, 0.05, 0.1, -0.18),
                rot_kf(0.5, 0.05, -0.1, 0.18),
                rot_kf(1.0, 0.05, 0.1, -0.18),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Head,
            vec![
                rot_kf(0.0, 0.0, 0.12, 0.1),
                rot_kf(0.5, 0.0, -0.12, -0.1),
                rot_kf(1.0, 0.0, 0.12, 0.1),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftUpperArm,
            vec![
                rot_kf(0.0, -0.45, -0.55, 0.0),
                rot_kf(0.5, 0.15, -0.2, 0.0),
                rot_kf(1.0, -0.45, -0.55, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperArm,
            vec![
                rot_kf(0.0, 0.15, 0.2, 0.0),
                rot_kf(0.5, -0.45, 0.55, 0.0),
                rot_kf(1.0, 0.15, 0.2, 0.0),
            ],
        );
        clips.push(MotionClip3D {
            id: "dance".into(),
            duration_ms: 2400,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks,
        });
    }

    // 6. coding
    {
        let mut tracks = Vec::new();
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Spine,
            vec![
                rot_kf(0.0, 0.12, 0.0, 0.0),
                rot_kf(0.5, 0.15, 0.0, 0.0),
                rot_kf(1.0, 0.12, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::Head,
            vec![
                rot_kf(0.0, 0.18, 0.0, -0.04),
                rot_kf(0.5, 0.22, 0.0, 0.04),
                rot_kf(1.0, 0.18, 0.0, -0.04),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftUpperArm,
            vec![
                rot_kf(0.0, -0.55, 0.0, 0.0),
                rot_kf(0.5, -0.58, 0.0, 0.0),
                rot_kf(1.0, -0.55, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightUpperArm,
            vec![
                rot_kf(0.0, -0.55, 0.0, 0.0),
                rot_kf(0.5, -0.58, 0.0, 0.0),
                rot_kf(1.0, -0.55, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::LeftLowerArm,
            vec![
                rot_kf(0.0, -0.82, 0.0, 0.0),
                rot_kf(0.25, -0.74, 0.0, 0.0),
                rot_kf(0.5, -0.84, 0.0, 0.0),
                rot_kf(0.75, -0.76, 0.0, 0.0),
                rot_kf(1.0, -0.82, 0.0, 0.0),
            ],
        );
        push_track(
            &mut tracks,
            &bone_map,
            CanonicalBone::RightLowerArm,
            vec![
                rot_kf(0.0, -0.74, 0.0, 0.0),
                rot_kf(0.25, -0.84, 0.0, 0.0),
                rot_kf(0.5, -0.76, 0.0, 0.0),
                rot_kf(0.75, -0.82, 0.0, 0.0),
                rot_kf(1.0, -0.74, 0.0, 0.0),
            ],
        );
        clips.push(MotionClip3D {
            id: "coding".into(),
            duration_ms: 2800,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks,
        });
    }

    clips
}

struct TargetBoneRest<'a> {
    bone_id: &'a str,
    parent_world_rot: Quat,
    rest_world_rot: Quat,
    rest_world_pos: Vec3,
}

fn sanitize_prefix(prefix: &str) -> String {
    let cleaned: String = prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    cleaned.trim_matches('_').to_string()
}

/// Retargets every animation clip in a loaded animated `.glb`/`.vrm` (`source_mesh`, already in
/// Voxlet Z-up space) onto `target_rig` by matching canonical humanoid bones via
/// [`classify_humanoid_bone`].
///
/// - Rotations are transferred as character-world delta rotations conjugated into each target
///   bone's rest frame so `target_rest * dq` matches the source motion regardless of Mixamo/VRM/
///   Rigify rest-pose axis conventions, while reducing to `IDENTITY` at rest pose.
/// - `Hips` translation deltas are scaled by the `target_hip_height / source_hip_height` ratio
///   (simultaneously adapting character proportions and source-meter -> target-voxel units).
/// - Emitted clips preserve duration and loop continuity (`LoopMode::Loop` when seamless,
///   `LoopMode::Once` otherwise), skip empty clips, apply `clip_prefix` when provided, and
///   deduplicate IDs against `target_rig.clips` and earlier emitted clips.
pub fn retarget_glb_animations_to_rig(
    source_mesh: &LoadedAnimatedGlb,
    target_rig: &RigTemplate,
    clip_prefix: Option<&str>,
) -> Vec<MotionClip3D> {
    retarget_with_report(
        source_mesh,
        target_rig,
        clip_prefix,
        &mut AnimImportReport::default(),
    )
}

pub fn retarget_with_report(
    source_mesh: &LoadedAnimatedGlb,
    target_rig: &RigTemplate,
    clip_prefix: Option<&str>,
    report: &mut AnimImportReport,
) -> Vec<MotionClip3D> {
    report
        .unsupported_channels
        .extend(source_mesh.unsupported_channels.iter().cloned());
    if source_mesh.joints.is_empty()
        || source_mesh.animations.is_empty()
        || target_rig.bones.is_empty()
    {
        return Vec::new();
    }

    // 1. Compute target rig rest world transforms and build canonical target bone map.
    let mut target_world_rots: Vec<Quat> = Vec::with_capacity(target_rig.bones.len());
    let mut target_world_pos: Vec<Vec3> = Vec::with_capacity(target_rig.bones.len());
    let mut target_map: HashMap<CanonicalBone, TargetBoneRest<'_>> = HashMap::new();

    for (bi, bone) in target_rig.bones.iter().enumerate() {
        let local_r = Quat::from_array(bone.rest_rotation_quat).normalize();
        let local_t = Vec3::from_array(bone.rest_offset);
        let (parent_rot, world_rot, world_pos) = match bone.parent_index {
            Some(pi) if (pi as usize) < bi => {
                let pr = target_world_rots[pi as usize];
                let pp = target_world_pos[pi as usize];
                (pr, (pr * local_r).normalize(), pp + pr * local_t)
            }
            _ => (Quat::IDENTITY, local_r, local_t),
        };
        target_world_rots.push(world_rot);
        target_world_pos.push(world_pos);

        if let Some(canon) = classify_humanoid_bone(&bone.id) {
            target_map.entry(canon).or_insert(TargetBoneRest {
                bone_id: bone.id.as_str(),
                parent_world_rot: parent_rot,
                rest_world_rot: world_rot,
                rest_world_pos: world_pos,
            });
        }
    }

    if target_map.is_empty() {
        return Vec::new();
    }

    // 2. Compute source joint rest world transforms and canonical joint map.
    let src_rest_locals: Vec<(Vec3, Quat, Vec3)> = source_mesh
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
    let src_rest_worlds = compute_joint_world_mats(&source_mesh.joints, &src_rest_locals);

    let mut src_world_rots: Vec<Quat> = Vec::with_capacity(source_mesh.joints.len());
    let mut src_parent_world_rots: Vec<Quat> = Vec::with_capacity(source_mesh.joints.len());
    let mut src_joint_canon: HashMap<usize, (CanonicalBone, Quat)> = HashMap::new();
    let mut src_hips_idx: Option<usize> = None;

    for (ji, j) in source_mesh.joints.iter().enumerate() {
        let local_r = src_rest_locals[ji].1;
        let pr = match j.parent_joint_idx {
            Some(pi) if pi < ji => src_world_rots[pi],
            _ => Quat::IDENTITY,
        };
        let wr = (pr * local_r).normalize();
        src_parent_world_rots.push(pr);
        src_world_rots.push(wr);

        if let Some(canon) = classify_humanoid_bone(&j.name) {
            src_joint_canon.insert(ji, (canon, local_r));
            if canon == CanonicalBone::Hips && src_hips_idx.is_none() {
                src_hips_idx = Some(ji);
            }
        }
    }

    if src_joint_canon.is_empty() {
        return Vec::new();
    }

    // Align horizontal facing yaw between source and target rigs (e.g. VRM 0.0 / Mixamo facing
    // opposite directions in world XY) using canonical shoulder or hip left->right axes.
    let mut src_canon_pos: HashMap<CanonicalBone, Vec3> = HashMap::new();
    for (&ji, &(canon, _)) in &src_joint_canon {
        src_canon_pos
            .entry(canon)
            .or_insert_with(|| src_rest_worlds[ji].w_axis.truncate());
    }
    let horizontal_lr = |map_get: &dyn Fn(CanonicalBone) -> Option<Vec3>| -> Option<Vec3> {
        for (l, r) in [
            (CanonicalBone::LeftUpperArm, CanonicalBone::RightUpperArm),
            (CanonicalBone::LeftUpperLeg, CanonicalBone::RightUpperLeg),
        ] {
            if let (Some(lp), Some(rp)) = (map_get(l), map_get(r)) {
                let d = Vec3::new(rp.x - lp.x, rp.y - lp.y, 0.0);
                if d.length_squared() > 1e-6 {
                    return Some(d.normalize());
                }
            }
        }
        None
    };
    let yaw_align = match (
        horizontal_lr(&|b| src_canon_pos.get(&b).copied()),
        horizontal_lr(&|b| target_map.get(&b).map(|t| t.rest_world_pos)),
    ) {
        (Some(src_lr), Some(tgt_lr)) => {
            let cross_z = src_lr.x * tgt_lr.y - src_lr.y * tgt_lr.x;
            let dot = src_lr.x * tgt_lr.x + src_lr.y * tgt_lr.y;
            let yaw = cross_z.atan2(dot);
            if yaw.abs() > 0.05 {
                Quat::from_rotation_z(yaw)
            } else {
                Quat::IDENTITY
            }
        }
        _ => Quat::IDENTITY,
    };
    let yaw_align_inv = yaw_align.inverse();

    // 3. Compute proportional Hips height ratio (source units -> target rig voxel units).
    let hip_scale = if let (Some(src_hi), Some(tgt_hips)) =
        (src_hips_idx, target_map.get(&CanonicalBone::Hips))
    {
        let src_hips_z = src_rest_worlds[src_hi].w_axis.z;
        let src_ground_z = if !source_mesh.base_mesh.triangles.is_empty() {
            bbox_of_tris(&source_mesh.base_mesh.triangles).0.z
        } else {
            src_rest_worlds
                .iter()
                .map(|m| m.w_axis.z)
                .fold(f32::INFINITY, f32::min)
        };
        let mut src_h = (src_hips_z - src_ground_z).abs();
        if src_h <= 1e-4 {
            src_h = src_hips_z.abs();
        }

        let mut tgt_h = tgt_hips.rest_world_pos.z.abs();
        if tgt_h <= 1e-4 {
            let tgt_min_z = target_world_pos
                .iter()
                .map(|p| p.z)
                .fold(f32::INFINITY, f32::min);
            tgt_h = (tgt_hips.rest_world_pos.z - tgt_min_z).abs();
        }

        if src_h > 1e-4 && tgt_h > 1e-4 {
            (tgt_h / src_h).clamp(1e-4, 1000.0)
        } else {
            1.0
        }
    } else {
        1.0
    };

    let node_to_joint: HashMap<usize, usize> = source_mesh
        .joints
        .iter()
        .enumerate()
        .map(|(ji, j)| (j.node_idx, ji))
        .collect();

    let clean_prefix = clip_prefix.map(sanitize_prefix).filter(|s| !s.is_empty());
    let mut used_ids: HashSet<String> = target_rig.clips.iter().map(|c| c.id.clone()).collect();
    let mut retargeted_clips = Vec::with_capacity(source_mesh.animations.len());

    let skip_pose_clips = source_mesh.animations.len() > 1
        && source_mesh
            .animations
            .iter()
            .enumerate()
            .any(|(ci, a)| !is_bind_or_tpose_clip_id(&sanitize_clip_id(&a.name, ci)));

    // 4. Retarget each animation clip across matched canonical bones.
    for (ci, anim) in source_mesh.animations.iter().enumerate() {
        let base_id = sanitize_clip_id(&anim.name, ci);
        if skip_pose_clips && is_bind_or_tpose_clip_id(&base_id) {
            continue;
        }
        let dur = anim.duration_sec.max(1.0 / 60.0);
        let mut animated_joints: Vec<usize> = anim
            .channels
            .iter()
            .filter_map(|ch| node_to_joint.get(&ch.joint_node_idx).copied())
            .collect();
        animated_joints.sort_unstable();
        animated_joints.dedup();

        let mut seen_canon: HashSet<CanonicalBone> = HashSet::new();
        let mut tracks: Vec<BoneTrack> = Vec::new();

        for ji in animated_joints {
            let Some(&(canon, src_rest_r)) = src_joint_canon.get(&ji) else {
                continue;
            };
            let Some(tgt) = target_map.get(&canon) else {
                continue;
            };
            if !seen_canon.insert(canon) {
                continue;
            }

            let sample_times =
                collect_bone_candidate_times(anim, source_mesh.joints[ji].node_idx, dur);

            let src_rest_t = src_rest_locals[ji].0;
            let src_rest_r_inv = src_rest_r.inverse();
            let src_parent_r = src_parent_world_rots[ji];
            let src_parent_r_inv = src_parent_r.inverse();
            let tgt_world_r = tgt.rest_world_rot;
            let tgt_world_r_inv = tgt_world_r.inverse();
            let tgt_parent_r_inv = tgt.parent_world_rot.inverse();

            let is_step = anim
                .channels
                .iter()
                .filter(|ch| node_to_joint.get(&ch.joint_node_idx) == Some(&ji))
                .all(|ch| ch.interpolation == GlbAnimInterpolation::Step);

            let mut keyframes = Vec::with_capacity(sample_times.len());
            let mut prev_q: Option<Quat> = None;

            for &t_sec in &sample_times {
                let (at, ar, _) = sample_joint_locals(&source_mesh.joints, anim, t_sec)[ji];

                // Character-world delta rotation from source rest pose -> yaw-aligned to target
                // facing direction -> conjugated into target bone local rest frame so runtime
                // `tgt_rest * dq` reproduces identical motion across Mixamo/VRM/Rigify rigs.
                let delta_parent = (ar * src_rest_r_inv).normalize();
                let delta_world = (src_parent_r * delta_parent * src_parent_r_inv).normalize();
                let delta_aligned = (yaw_align * delta_world * yaw_align_inv).normalize();
                let mut dq = (tgt_world_r_inv * delta_aligned * tgt_world_r).normalize();

                if let Some(pq) = prev_q {
                    if pq.dot(dq) < 0.0 {
                        dq = -dq;
                    }
                }
                prev_q = Some(dq);

                let translation = if canon == CanonicalBone::Hips {
                    let world_delta = yaw_align * (src_parent_r * (at - src_rest_t));
                    ((tgt_parent_r_inv * world_delta) * hip_scale).to_array()
                } else {
                    [0.0, 0.0, 0.0]
                };

                keyframes.push(BoneKeyframe {
                    t: (t_sec / dur).clamp(0.0, 1.0),
                    translation,
                    rotation_quat: dq.to_array(),
                    easing: if is_step {
                        EasingKind::StepHold
                    } else {
                        EasingKind::Linear
                    },
                    ..Default::default()
                });
            }

            if !keyframes.is_empty() {
                tracks.push(BoneTrack {
                    bone_id: tgt.bone_id.to_string(),
                    keyframes,
                });
            }
        }

        if tracks.is_empty() {
            continue;
        }

        let candidate = match &clean_prefix {
            Some(pref) => format!("{pref}_{base_id}"),
            None => base_id,
        };
        let clip_id = if used_ids.insert(candidate.clone()) {
            candidate
        } else {
            let mut suffix = 2usize;
            loop {
                let next = format!("{candidate}_{suffix}");
                if used_ids.insert(next.clone()) {
                    break next;
                }
                suffix += 1;
            }
        };

        report.clips.push(super::sampling::adapt(
            &target_rig.bones,
            &mut tracks,
            anim,
            &clip_id,
            hip_scale,
        ));
        let mode = if is_clip_loop_seamless(&tracks) {
            LoopMode::Loop
        } else {
            LoopMode::Once
        };

        retargeted_clips.push(MotionClip3D {
            id: clip_id,
            duration_ms: (dur * 1000.0).round().max(16.0) as u32,
            mode,
            art_tick_hz: 0,
            tracks,
        });
    }

    retargeted_clips
}

/// Loads an external animated `.glb`/`.vrm` clip file and retargets its animations onto
/// `target_rig`.
pub fn load_and_retarget_glb_clips(
    path: &Path,
    target_rig: &RigTemplate,
) -> Result<Vec<MotionClip3D>, CompileError> {
    let source_mesh = load_animated_glb_file(path)?;
    Ok(retarget_glb_animations_to_rig(
        &source_mesh,
        target_rig,
        None,
    ))
}
