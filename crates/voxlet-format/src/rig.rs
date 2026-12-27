//! Rig definitions, animation tracks and socket bindings.

use crate::drivers;
use serde::{Deserialize, Serialize};

/// Analytic 2-bone IK chain specification attached to a rig bone (arms, legs, boat poles).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoBoneIkSpec {
    pub upper_len: f32,
    pub lower_len: f32,
    pub rest_target: [f32; 3],
    pub pole_hint: [f32; 3],
    pub upper_brick_id: String,
    pub lower_brick_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BoneVisual {
    Empty,
    Brick {
        brick_id: String,
        default_frame: u16,
    },
    PixelCard {
        card_id: String,
        size_voxels: [f32; 2],
    },
    IkLimb(TwoBoneIkSpec),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RigBoneSpec {
    pub id: String,
    pub parent_index: Option<u16>,
    pub rest_offset: [f32; 3],
    pub rest_rotation_quat: [f32; 4], // [x, y, z, w]
    pub rest_scale: [f32; 3],
    pub visual: BoneVisual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EasingKind {
    Linear,
    EaseInOutSine,
    EaseOutCubic,
    EaseInOutCubic,
    StepHold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopMode {
    Loop,
    Once,
    Hold,
    PingPong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BoneKeyframe {
    pub t: f32, // normalized [0.0 .. 1.0]
    pub translation: [f32; 3],
    pub rotation_quat: [f32; 4],
    pub scale: [f32; 3],
    pub twist_yaw: f32,
    pub bend: f32,
    pub ik_target_delta: [f32; 3],
    pub frame_index: u16,
    pub easing: EasingKind,
}

impl Default for BoneKeyframe {
    fn default() -> Self {
        Self {
            t: 0.0,
            translation: [0.0, 0.0, 0.0],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            twist_yaw: 0.0,
            bend: 0.0,
            ik_target_delta: [0.0, 0.0, 0.0],
            frame_index: 0,
            easing: EasingKind::EaseInOutSine,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneTrack {
    pub bone_id: String,
    pub keyframes: Vec<BoneKeyframe>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionClip3D {
    pub id: String,
    pub duration_ms: u32,
    pub mode: LoopMode,
    /// `0` = continuous 60/120Hz interpolation; `> 0` (e.g. `12`) = crisp pixel-art stepped frame cadence.
    pub art_tick_hz: u8,
    pub tracks: Vec<BoneTrack>,
}

/// A swappable modular rigid accessory/part option attachable to a [`RigSocketSpec`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocketPartOption {
    pub id: String,
    pub label: String,
    pub visual: BoneVisual,
}

/// Named modular attachment socket mounted rigidly to a skeleton bone (`head_top`, `hand_r`, `back`, etc.).
/// Enables Lego-style runtime part swapping (hats, props, wings, tools) with zero mesh deformation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RigSocketSpec {
    pub id: String,
    pub label: String,
    pub bone_id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub local_offset: [f32; 3],
    #[serde(default = "default_identity_quat")]
    pub local_rotation_quat: [f32; 4],
    #[serde(default = "default_unit_scale")]
    pub local_scale: [f32; 3],
    #[serde(default)]
    pub default_part_id: Option<String>,
    #[serde(default)]
    pub allowed_parts: Vec<SocketPartOption>,
    /// Optional bone IDs whose base visuals are hidden whenever a part is equipped in this socket
    /// (e.g., hiding an antenna bone when equipping a crown or helmet on `head_top`).
    #[serde(default)]
    pub hides_bones: Vec<String>,
}

fn default_identity_quat() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

fn default_unit_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RigTemplate {
    pub id: String,
    pub bones: Vec<RigBoneSpec>,
    pub clips: Vec<MotionClip3D>,
    /// Reference stride speed (voxels/sec) for `walk` clips to eliminate foot-sliding automatically.
    pub walk_reference_speed: f32,
    /// Optional modular rigid attachment sockets for runtime part/accessory swapping.
    #[serde(default)]
    pub sockets: Vec<RigSocketSpec>,
    /// Optional rig data carried explicitly by `.vxc` v6 and `.vxpack` v5/v6.
    /// Skipped here to preserve legacy binary layouts.
    #[serde(skip)]
    pub extensions: Option<drivers::RigExtensions>,
}
