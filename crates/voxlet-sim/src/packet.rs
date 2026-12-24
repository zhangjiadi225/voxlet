//! Host-to-engine lightweight `packet` protocol modeled after `longbridge/nsh`.
//!
//! React Native (`Prop("packet")` / `send("patch", ...)`), Web Studio, and CLI drive the
//! dedicated Rust engine thread via compact typed JSON packets rather than per-frame bridge calls.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum HostPacket {
    /// Smoothly or immediately adjust day-to-lantern-night blend (`0.0` day .. `1.0` night).
    SetNightBlend { value: f32 },
    /// Pan oblique scroll camera in world plane (`dx` along scroll, `dy` across river depth).
    PanCamera { dx: f32, dy: f32 },
    /// Zoom orthographic height (`factor < 1.0` zooms in, `> 1.0` zooms out).
    ZoomCamera { factor: f32 },
    /// Orbit camera yaw/pitch offset for inspecting 3D voxel depth.
    OrbitCamera { dyaw: f32, dpitch: f32 },
    /// Snap or glide camera to a named bookmark (`"overview"`, `"bridge_crisis"`, `"wine_tavern"`, etc.).
    SelectPreset { id: String },
    /// Toggle automated traditional right-to-left handscroll unroll tour (`右起左收`).
    SetTourPlaying { playing: bool },
    /// Pause or resume world simulation clock.
    SetPaused { paused: bool },
    /// Adjust simulation playback speed multiplier (`0.25 .. 4.0`).
    SetTimeScale { scale: f32 },
    /// Scrub deterministically to an exact simulation timestamp in milliseconds.
    SeekTimeMs { time_ms: u64 },
    /// Switch a specific actor (or `"*"` for all actors) to a named `MotionClip3D` at runtime.
    PlayActorClip { actor_id: String, clip_id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum EngineEvent {
    Ready {
        bundle_id: String,
        chunks: usize,
        bricks: usize,
        actors: usize,
    },
    DirectorCueChanged {
        cue_id: String,
        active: bool,
    },
    PresetReached {
        id: String,
    },
}
