//! Actor placement, navigation, director cues and camera tracks.

use crate::EasingKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceMode {
    /// Snaps to base terrain heightmap (`Ground`).
    Ground,
    /// Snaps to named `ElevatedDeckSpan` if inside bounds, falling back to `Ground` on approach ramps.
    ElevatedOrGround,
    /// Floats on `WaterRegionSpec.surface_z` with gentle current roll/pitch buoyancy.
    WaterBuoyant,
    /// Uses raw world Z without surface clamping (flying birds, hanging lanterns).
    Free3D,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NavSpline {
    pub id: String,
    pub waypoints: Vec<[f32; 3]>,
    pub closed_loop: bool,
    pub surface_mode: SurfaceMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplineStop {
    /// Normalized progress `[0.0 .. 1.0]` along the spline where the citizen pauses.
    pub progress_u: f32,
    pub hold_ms: u32,
    pub clip_id: String,
    pub face_yaw: Option<f32>,
}

/// Autonomous continuous animation behavior for living crowds, boats, trackers, and merchants.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ActorBehavior {
    Stationary {
        clip_id: String,
        phase_offset_ms: u32,
    },
    SplinePatrol {
        spline_id: String,
        speed_vps: f32,
        initial_progress_u: f32,
        lateral_offset: f32,
        walk_clip_id: String,
        stops: Vec<SplineStop>,
    },
    /// Towpath trackers (`纤夫`) or escort guards moving in formation with a lead boat/carriage!
    FormationFollow {
        leader_actor_id: String,
        spline_id: String,
        progress_delta_u: f32,
        lateral_offset: f32,
        active_clip_id: String,
    },
    /// A stationary actor whose authored clock can be addressed by group.
    Synced {
        group: String,
        clip_id: String,
        phase_offset_ms: u32,
    },
}

impl ActorBehavior {
    pub fn is_stationary(&self) -> bool {
        matches!(self, Self::Stationary { .. } | Self::Synced { .. })
    }

    pub fn sync_group(&self) -> Option<&str> {
        match self {
            Self::Synced { group, .. } => Some(group),
            _ => None,
        }
    }

    pub fn phase_ms(&self) -> u32 {
        match self {
            Self::Synced {
                phase_offset_ms, ..
            }
            | Self::Stationary {
                phase_offset_ms, ..
            } => *phase_offset_ms,
            _ => 0,
        }
    }
}

/// Per-actor bone visual override enabling 1 shared rig template + 50 costume/hat/prop bricks -> 800 unique citizens!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneVisualOverride {
    pub bone_id: String,
    pub brick_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneActorSpec {
    pub id: String,
    pub role_tag: String,
    pub rig_id: String,
    pub initial_position: [f32; 3],
    pub initial_yaw: f32,
    pub scale: f32,
    pub surface_mode: SurfaceMode,
    pub outline_group: u16,
    /// Optional palette index remap `(from_slot, to_slot)` for instant costume color variation!
    #[serde(default)]
    pub palette_remap: Vec<(u8, u8)>,
    #[serde(default)]
    pub visual_overrides: Vec<BoneVisualOverride>,
    pub behavior: ActorBehavior,
}

/// Spatial or temporal condition for a director cue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DirectorTrigger {
    /// Fires continuously with smooth envelope `[0..1]` while `actor_id`'s world X is inside `[x_enter .. x_exit]`.
    ActorXWindow {
        actor_id: String,
        x_enter: f32,
        x_peak_start: f32,
        x_peak_end: f32,
        x_exit: f32,
    },
    /// Fires on global timeline window `[start_ms .. end_ms]` (modular over `cycle_ms`).
    TimeWindow {
        cycle_ms: u32,
        start_ms: u32,
        peak_start_ms: u32,
        peak_end_ms: u32,
        end_ms: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DirectorAction {
    /// Blend a target bone rotation using the trigger envelope.
    BoneRotationOverride {
        actor_id: String,
        bone_id: String,
        target_euler_zyx: [f32; 3], // [yaw, pitch, roll] in radians
    },
    /// Switches matching actors (by exact ID or `role_tag` prefix) to a dramatic reaction clip & facing target!
    CrowdReaction {
        role_tag_match: String,
        reaction_clip_id: String,
        look_at_actor_id: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectorCueSpec {
    pub id: String,
    pub name: String,
    pub trigger: DirectorTrigger,
    pub actions: Vec<DirectorAction>,
}

/// Saved camera target, orientation and vertical span.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraPreset {
    pub id: String,
    pub name: String,
    pub target: [f32; 3],
    /// Horizontal azimuth in radians. Zero faces the positive Y axis.
    pub yaw_rad: f32,
    /// Pitch in radians. Positive angles look down.
    pub pitch_rad: f32,
    /// Visible vertical world span in voxels (orthographic zoom).
    pub ortho_height_voxels: f32,
}

impl Default for CameraPreset {
    fn default() -> Self {
        Self {
            id: "overview".to_string(),
            name: "Overview".to_string(),
            target: [0.0, 0.0, 18.0],
            yaw_rad: 0.22,
            pitch_rad: 0.52,
            ortho_height_voxels: 115.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraKeyframe {
    pub time_ms: u32,
    pub target: [f32; 3],
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub ortho_height_voxels: f32,
    pub easing: EasingKind,
}
