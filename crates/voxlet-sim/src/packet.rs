//! Typed JSON commands from a host and events returned by the simulation.
//! Execution and per-target reporting share one dispatch path.

use serde::{Deserialize, Serialize};
use voxlet_format::media::{ParticleFieldState, ReconstructionMode};
use voxlet_format::{AgentBehaviorState, AgentStateMachineSpec, ParticleMotion};

/// One host-owned local transform override. The actor's clock drives both clips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorPoseLayer {
    pub root_bone_id: String,
    pub clip_id: String,
    pub weight: f32,
}

/// A subtree driven by elapsed scene time. Omitting the start retains the
/// current cue for this root and clip, or starts a new one at dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimedActorPoseLayer {
    pub root_bone_id: String,
    pub clip_id: String,
    pub weight: f32,
    #[serde(
        default,
        deserialize_with = "supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub start_ms: Option<u64>,
}

/// Damped release about a local joint axis. Angles are additive to the clip.
/// The travel limit is measured from rest, and applies only to the visible result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointSpring {
    pub bone_id: String,
    pub axis: [f32; 3],
    pub rest_deg: f32,
    pub initial_deg: f32,
    pub max_deg: f32,
    pub frequency_hz: f32,
    pub damping_ratio: f32,
    #[serde(default)]
    pub velocity_deg_s: f32,
    #[serde(
        default,
        deserialize_with = "supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub start_ms: Option<u64>,
}

// A misplaced start_ms must not silently trigger a cue now or reuse the old
// origin. Keep strict envelopes local to the two scene-clock commands.
fn pose_layers_packet<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<(String, Vec<TimedActorPoseLayer>), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Packet {
        actor_id: String,
        layers: Vec<TimedActorPoseLayer>,
    }
    let packet = Packet::deserialize(input)?;
    Ok((packet.actor_id, packet.layers))
}

fn joint_spring_packet<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<(String, Vec<JointSpring>), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Packet {
        actor_id: String,
        joints: Vec<JointSpring>,
    }
    let packet = Packet::deserialize(input)?;
    Ok((packet.actor_id, packet.joints))
}

/// Offset on the authored action clock, independent of the drawing cadence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipMarker {
    pub name: String,
    pub time_ms: u32,
}

// JSON null (including non-finite numbers silently rewritten by some hosts)
// must never turn a malformed transform or visibility filter into an omitted field.
pub(crate) fn supplied<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum HostPacket {
    /// Smoothly or immediately adjust day-to-lantern-night blend (`0.0` day .. `1.0` night).
    SetNightBlend { value: f32 },
    /// Restore a recorded orthographic camera immediately, cancelling any tour or tween.
    SetCamera {
        target: [f32; 3],
        yaw_rad: f32,
        pitch_rad: f32,
        ortho_height_voxels: f32,
    },
    /// Pan oblique scroll camera in world plane (`dx` along scroll, `dy` across river depth).
    PanCamera { dx: f32, dy: f32 },
    /// Zoom orthographic height (`factor < 1.0` zooms in, `> 1.0` zooms out).
    ZoomCamera { factor: f32 },
    /// Orbit camera yaw/pitch offset for inspecting 3D voxel depth.
    OrbitCamera { dyaw: f32, dpitch: f32 },
    /// Snap or glide camera to a named bookmark (`"overview"`, `"bridge_crisis"`, `"wine_tavern"`, etc.).
    SelectPreset { id: String },
    /// Toggle automatic playback of the configured camera track.
    SetTourPlaying { playing: bool },
    /// Pause or resume world simulation clock.
    SetPaused { paused: bool },
    /// Signed speed (magnitude 0.1 .. 6). Negative plays stationary casts backward.
    SetTimeScale { scale: f32 },
    /// Scrub deterministically to an exact simulation timestamp in milliseconds.
    SeekTimeMs { time_ms: u64 },
    /// Seek the scene clock and optionally one named group. "*" selects all stationary actors.
    SeekTimeline {
        time_ms: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
    },
    /// Switch a specific actor (or `"*"` for all actors) to a named `MotionClip3D` at runtime.
    PlayActorClip { actor_id: String, clip_id: String },
    /// Blend another clip's local transforms on one subtree. Explicit null clears.
    SetActorPoseLayer {
        actor_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        layer: Option<ActorPoseLayer>,
    },
    /// Replace the actor's entire pose selection. Roots must be disjoint. [] clears.
    #[serde(deserialize_with = "pose_layers_packet")]
    SetActorPoseLayers {
        actor_id: String,
        layers: Vec<TimedActorPoseLayer>,
    },
    /// Replace all joint releases on one actor. Omit start_ms to trigger now. [] clears.
    #[serde(deserialize_with = "joint_spring_packet")]
    SetActorJointSprings {
        actor_id: String,
        joints: Vec<JointSpring>,
    },
    /// Replace one instance's action markers. Null unsubscribes, [] observes completion only.
    SetClipMarkers {
        actor_id: String,
        clip_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        markers: Option<Vec<ClipMarker>>,
    },
    /// Play a checked list of clips, keeping the last clip's authored looping mode.
    PlayActorSequence {
        actor_id: String,
        clips: Vec<String>,
        #[serde(default)]
        priority: u8,
    },
    /// Set one actor's unwrapped local clock without moving the scene or any other actor.
    SeekActorTimeMs {
        actor_id: String,
        clip_id: String,
        time_ms: u64,
    },
    /// Instantiate a loaded stationary template with fresh playback, equipment and agent state.
    SpawnActor {
        actor_id: String,
        template_id: String,
        position: [f32; 3],
        yaw: f32,
    },
    /// Only instances created at runtime can be removed through this command.
    DespawnActor { actor_id: String },
    /// Place one stationary instance at an absolute world pose, preserving animation clocks.
    SetActorTransform {
        actor_id: String,
        position: [f32; 3],
        yaw: f32,
        /// Absolute uniform scale. Omit to keep the current size.
        #[serde(
            default,
            deserialize_with = "supplied",
            skip_serializing_if = "Option::is_none"
        )]
        scale: Option<f32>,
        /// Zero (default) places immediately. Otherwise ease from the live pose in scene time.
        #[serde(default)]
        duration_ms: u32,
    },
    /// Restore the authored, surface-adjusted placement without restarting the clip.
    ResetActorTransform { actor_id: String },
    /// Scrub a specific actor (or `"*"`) directly to a clip progress (`0.0..1.0`) or exact local keyframe index.
    SeekActorClip {
        actor_id: String,
        clip_id: String,
        progress: f32,
        frame_index: Option<u32>,
    },
    /// Replace one actor's temporary bone orientation in its parent's coordinates.
    /// The absolute [x, y, z, w] rotation includes the rest orientation. Send
    /// explicit null for the same bone to return to normal playback.
    SetBonePreview {
        actor_id: String,
        bone_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        rotation_quat: Option<[f32; 4]>,
    },
    /// Temporarily replace one view-relative bone driver's rotation sample.
    /// Send explicit null for the same driver and input to restore the authored key.
    SetViewRotationPreview {
        actor_id: String,
        driver_id: String,
        input_deg: f32,
        #[serde(deserialize_with = "Option::deserialize")]
        rotation_quat: Option<[f32; 4]>,
    },
    SetParticleEmitter {
        enabled: bool,
        rate: f32,
        origin: [f32; 3],
        speed: f32,
        spread: f32,
        lifetime_sec: f32,
        gravity: f32,
        size: f32,
        color_rgba: [u8; 4],
        end_color_rgba: [u8; 4],
        emissive: f32,
        drag: f32,
        bounce: f32,
    },
    SpawnParticleBurst {
        count: u32,
        origin: [f32; 3],
        speed: f32,
        spread: f32,
        lifetime_sec: f32,
        gravity: f32,
        size: f32,
        color_rgba: [u8; 4],
        end_color_rgba: [u8; 4],
        emissive: f32,
        drag: f32,
        bounce: f32,
    },
    /// Set manual 3D GPU pixel shatter dispersion (`0.0` intact .. `1.0` exploded cloud).
    SetShatter { amount: f32 },
    /// Trigger a deterministic 2.8s burst -> swirl -> magnet-reassemble GPU pixel explosion pulse.
    TriggerShatter,
    /// Set manual 3D GPU pixel singularity collapse (`0.0` intact .. `1.0` collapsed center point).
    SetImplode { amount: f32 },
    /// Trigger a deterministic 2.8s vortex collapse to a single glowing center point -> restore pulse.
    TriggerImplode,
    /// Play one cycle against scene time on one actor or "*".
    PlayActorParticles {
        actor_id: String,
        motion: ParticleMotion,
        duration_ms: u32,
    },
    /// Hold one normalized sample. Either endpoint clears the actor's cue.
    SetActorParticles {
        actor_id: String,
        motion: ParticleMotion,
        progress: f32,
    },
    /// Configure Cubic-Bezier animation curve, sub-frame pixel flow, and cross-clip pixel morphing.
    SetTransitionConfig {
        p1x: f32,
        p1y: f32,
        p2x: f32,
        p2y: f32,
        duration_ms: f32,
        subframe_smooth: bool,
        clip_morph: bool,
        arc_strength: f32,
    },
    /// Set manual pixel-art upscale factor (`1..=8`) overriding the renderer default.
    SetPixelUpscale { upscale: u32 },
    /// Transition an agent actor (or `"*"`) into a high-level behavioral state.
    SetAgentState {
        actor_id: String,
        state: AgentBehaviorState,
    },
    /// Steer actor gaze/look-at offset in normalized `[-1.0 .. 1.0]` screen space.
    SetLookAt { actor_id: String, x: f32, y: f32 },
    /// Drive actor audio/speech lip-sync bounce (`0.0 .. 1.0`).
    SetAudioLevel { actor_id: String, level: f32 },
    /// Show or clear a floating world-anchored speech bubble above an actor.
    SetSpeechBubble {
        actor_id: String,
        text: String,
        emoji: Option<String>,
        duration_ms: u32,
    },
    /// Configure transparent overlay background, shallow parallax, tilt-shift DoF, and sprite normal lighting.
    SetRenderStyle {
        transparent_bg: bool,
        parallax_strength: f32,
        dof_strength: f32,
        sprite_lighting: f32,
    },
    /// Configure procedural breathing/sway secondary motion parameters.
    SetSecondaryMotion {
        enabled: bool,
        breathing_amp: f32,
        sway_amp: f32,
    },
    /// Apply pointer drag or poke spring impulse to an actor (or `"*"`).
    PointerInteract {
        actor_id: String,
        dx: f32,
        dy: f32,
        impulse: bool,
    },
    /// Install a declarative behavioral state machine mapping agent states to clips, transition durations, and secondary motion.
    SetAgentStateMachine { spec: AgentStateMachineSpec },
    /// Trigger an expressive emotion state and floating burst above an actor (or `"*"`).
    SetEmotion {
        actor_id: String,
        emotion: String,
        intensity: f32,
    },
    /// Set a Rive-style numeric/bool/trigger parameter on an actor (or `"*"`).
    SetAgentParam {
        actor_id: String,
        name: String,
        value: f32,
    },
    /// Clear a host parameter override on an actor (or `"*"`), restoring the current track/default value.
    ClearAgentParam { actor_id: String, name: String },
    /// Attach or detach (`part_id: None`) a modular rigid part/accessory on a named rig socket.
    SetSocketPart {
        actor_id: String,
        socket_id: String,
        part_id: Option<String>,
    },
    /// Remove an instance override. Setting a null part instead explicitly detaches it.
    ClearSocketPart { actor_id: String, socket_id: String },
    /// Replace up to four dense-voxel material indices. An empty list restores the authored palette.
    SetActorPalette {
        actor_id: String,
        remap: Vec<(u8, u8)>,
    },
    /// Configure 3D hollow surface particle (`SurfelAsset`) rendering options at runtime:
    /// optional 1px silhouette outline override, progressive LOD budget multiplier (`0.25 .. 2.0`),
    /// and GPU Compute skinning pre-transform toggle.
    SetSurfelStyle {
        outline: Option<bool>,
        lod_bias: f32,
        use_compute_skin: bool,
    },
}

/// Native media has a separate dispatch path from the world simulation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum MediaPacket {
    SeekMediaFrame {
        frame_id: u32,
    },
    SetLayerTransform {
        layer_id: String,
        transform_2d: [f32; 6],
        opacity: f32,
    },
    SetLayerVisible {
        layer_id: String,
        visible: bool,
    },
    SetParticleField {
        field: ParticleFieldState,
    },
    RestoreReconstruction {
        #[serde(default)]
        mode: ReconstructionMode,
    },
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
    /// Radius crossing observed on this playback sample. The index identifies
    /// the rule in the currently loaded contact table.
    ContactChanged {
        contact_index: usize,
        source_id: String,
        target_id: String,
        actor_id: String,
        active: bool,
        at_ms: u64,
    },
    PresetReached {
        id: String,
    },
    /// The crossing occurs at scene time at_ms, even between two rendered frames.
    ClipMarker {
        actor_id: String,
        clip_id: String,
        name: String,
        clip_time_ms: u32,
        clock_ms: u64,
        direction: i8,
        sequence_index: Option<usize>,
        at_ms: f64,
    },
    ClipEnded {
        actor_id: String,
        clip_id: String,
        clock_ms: u64,
        sequence_index: Option<usize>,
        next_clip_id: Option<String>,
        at_ms: f64,
    },
    /// Playback continued after reaching the notification budget. Reobserve before retrying.
    AnimationOverflow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_packet_and_event_tags_match_typescript_protocol() {
        let samples = vec![
            (HostPacket::SetNightBlend { value: 0.5 }, "setNightBlend"),
            (
                HostPacket::SetCamera {
                    target: [1.0; 3],
                    yaw_rad: 0.25,
                    pitch_rad: 0.5,
                    ortho_height_voxels: 32.0,
                },
                "setCamera",
            ),
            (HostPacket::PanCamera { dx: 1.0, dy: 2.0 }, "panCamera"),
            (HostPacket::ZoomCamera { factor: 1.0 }, "zoomCamera"),
            (
                HostPacket::OrbitCamera {
                    dyaw: 0.1,
                    dpitch: 0.0,
                },
                "orbitCamera",
            ),
            (
                HostPacket::SelectPreset { id: "hero".into() },
                "selectPreset",
            ),
            (
                HostPacket::SetTourPlaying { playing: true },
                "setTourPlaying",
            ),
            (HostPacket::SetPaused { paused: false }, "setPaused"),
            (HostPacket::SetTimeScale { scale: 1.0 }, "setTimeScale"),
            (HostPacket::SeekTimeMs { time_ms: 500 }, "seekTimeMs"),
            (
                HostPacket::SeekTimeline {
                    time_ms: 500,
                    group: Some("a".into()),
                },
                "seekTimeline",
            ),
            (
                HostPacket::SpawnActor {
                    actor_id: "copy".into(),
                    template_id: "a".into(),
                    position: [0.; 3],
                    yaw: 0.,
                },
                "spawnActor",
            ),
            (
                HostPacket::DespawnActor {
                    actor_id: "copy".into(),
                },
                "despawnActor",
            ),
            (
                HostPacket::SetActorTransform {
                    actor_id: "a".into(),
                    position: [1., 2., 3.],
                    yaw: 0.5,
                    scale: Some(1.5),
                    duration_ms: 240,
                },
                "setActorTransform",
            ),
            (
                HostPacket::ResetActorTransform {
                    actor_id: "a".into(),
                },
                "resetActorTransform",
            ),
            (
                HostPacket::PlayActorClip {
                    actor_id: "a".into(),
                    clip_id: "idle".into(),
                },
                "playActorClip",
            ),
            (
                HostPacket::SetActorPoseLayer {
                    actor_id: "a".into(),
                    layer: Some(ActorPoseLayer {
                        root_bone_id: "arm".into(),
                        clip_id: "wave".into(),
                        weight: 0.75,
                    }),
                },
                "setActorPoseLayer",
            ),
            (
                HostPacket::SetActorPoseLayers {
                    actor_id: "a".into(),
                    layers: vec![TimedActorPoseLayer {
                        root_bone_id: "arm".into(),
                        clip_id: "wave".into(),
                        weight: 0.75,
                        start_ms: Some(125),
                    }],
                },
                "setActorPoseLayers",
            ),
            (
                HostPacket::SetActorJointSprings {
                    actor_id: "a".into(),
                    joints: vec![JointSpring {
                        bone_id: "tip".into(),
                        axis: [0., 0., 1.],
                        rest_deg: 0.,
                        initial_deg: 15.,
                        max_deg: 30.,
                        frequency_hz: 3.,
                        damping_ratio: 0.5,
                        velocity_deg_s: 0.,
                        start_ms: None,
                    }],
                },
                "setActorJointSprings",
            ),
            (
                HostPacket::SetClipMarkers {
                    actor_id: "a".into(),
                    clip_id: "wave".into(),
                    markers: Some(vec![ClipMarker {
                        name: "accent".into(),
                        time_ms: 120,
                    }]),
                },
                "setClipMarkers",
            ),
            (
                HostPacket::PlayActorSequence {
                    actor_id: "a".into(),
                    clips: vec!["wave".into(), "idle".into()],
                    priority: 1,
                },
                "playActorSequence",
            ),
            (
                HostPacket::SeekActorTimeMs {
                    actor_id: "a".into(),
                    clip_id: "idle".into(),
                    time_ms: 250,
                },
                "seekActorTimeMs",
            ),
            (
                HostPacket::SeekActorClip {
                    actor_id: "a".into(),
                    clip_id: "idle".into(),
                    progress: 0.5,
                    frame_index: Some(2),
                },
                "seekActorClip",
            ),
            (
                HostPacket::SetBonePreview {
                    actor_id: "a".into(),
                    bone_id: "root".into(),
                    rotation_quat: Some([0., 0., 0., 1.]),
                },
                "setBonePreview",
            ),
            (
                HostPacket::SetViewRotationPreview {
                    actor_id: "a".into(),
                    driver_id: "turn".into(),
                    input_deg: 30.,
                    rotation_quat: None,
                },
                "setViewRotationPreview",
            ),
            (
                HostPacket::SetParticleEmitter {
                    enabled: true,
                    rate: 12.0,
                    origin: [0.0; 3],
                    speed: 5.0,
                    spread: 0.2,
                    lifetime_sec: 1.0,
                    gravity: -9.8,
                    size: 1.0,
                    color_rgba: [255; 4],
                    end_color_rgba: [0; 4],
                    emissive: 0.5,
                    drag: 0.1,
                    bounce: 0.4,
                },
                "setParticleEmitter",
            ),
            (
                HostPacket::SpawnParticleBurst {
                    count: 4,
                    origin: [0.0; 3],
                    speed: 5.0,
                    spread: 0.2,
                    lifetime_sec: 1.0,
                    gravity: -9.8,
                    size: 1.0,
                    color_rgba: [255; 4],
                    end_color_rgba: [0; 4],
                    emissive: 0.5,
                    drag: 0.1,
                    bounce: 0.4,
                },
                "spawnParticleBurst",
            ),
            (HostPacket::SetShatter { amount: 0.2 }, "setShatter"),
            (HostPacket::TriggerShatter, "triggerShatter"),
            (HostPacket::SetImplode { amount: 0.2 }, "setImplode"),
            (HostPacket::TriggerImplode, "triggerImplode"),
            (
                HostPacket::PlayActorParticles {
                    actor_id: "a".into(),
                    motion: ParticleMotion::Eclipse,
                    duration_ms: 9000,
                },
                "playActorParticles",
            ),
            (
                HostPacket::SetActorParticles {
                    actor_id: "a".into(),
                    motion: ParticleMotion::Transit,
                    progress: 0.5,
                },
                "setActorParticles",
            ),
            (
                HostPacket::SetTransitionConfig {
                    p1x: 0.22,
                    p1y: 1.0,
                    p2x: 0.36,
                    p2y: 1.0,
                    duration_ms: 480.0,
                    subframe_smooth: true,
                    clip_morph: true,
                    arc_strength: 0.42,
                },
                "setTransitionConfig",
            ),
            (
                HostPacket::SetPixelUpscale { upscale: 2 },
                "setPixelUpscale",
            ),
            (
                HostPacket::SetAgentState {
                    actor_id: "a".into(),
                    state: AgentBehaviorState::Coding,
                },
                "setAgentState",
            ),
            (
                HostPacket::SetLookAt {
                    actor_id: "a".into(),
                    x: 0.2,
                    y: -0.1,
                },
                "setLookAt",
            ),
            (
                HostPacket::SetAudioLevel {
                    actor_id: "a".into(),
                    level: 0.6,
                },
                "setAudioLevel",
            ),
            (
                HostPacket::SetSpeechBubble {
                    actor_id: "a".into(),
                    text: "hi".into(),
                    emoji: Some("👋".into()),
                    duration_ms: 2000,
                },
                "setSpeechBubble",
            ),
            (
                HostPacket::SetRenderStyle {
                    transparent_bg: true,
                    parallax_strength: 0.35,
                    dof_strength: 0.25,
                    sprite_lighting: 0.5,
                },
                "setRenderStyle",
            ),
            (
                HostPacket::SetSecondaryMotion {
                    enabled: true,
                    breathing_amp: 0.35,
                    sway_amp: 0.04,
                },
                "setSecondaryMotion",
            ),
            (
                HostPacket::PointerInteract {
                    actor_id: "a".into(),
                    dx: 1.0,
                    dy: -0.5,
                    impulse: true,
                },
                "pointerInteract",
            ),
            (
                HostPacket::SetAgentStateMachine {
                    spec: AgentStateMachineSpec::default(),
                },
                "setAgentStateMachine",
            ),
            (
                HostPacket::SetEmotion {
                    actor_id: "a".into(),
                    emotion: "sparkle".into(),
                    intensity: 1.0,
                },
                "setEmotion",
            ),
            (
                HostPacket::SetAgentParam {
                    actor_id: "a".into(),
                    name: "energy".into(),
                    value: 0.75,
                },
                "setAgentParam",
            ),
            (
                HostPacket::ClearAgentParam {
                    actor_id: "a".into(),
                    name: "energy".into(),
                },
                "clearAgentParam",
            ),
            (
                HostPacket::SetSocketPart {
                    actor_id: "a".into(),
                    socket_id: "head_top".into(),
                    part_id: Some("crown".into()),
                },
                "setSocketPart",
            ),
            (
                HostPacket::ClearSocketPart {
                    actor_id: "a".into(),
                    socket_id: "head_top".into(),
                },
                "clearSocketPart",
            ),
            (
                HostPacket::SetActorPalette {
                    actor_id: "a".into(),
                    remap: vec![(1, 2)],
                },
                "setActorPalette",
            ),
            (
                HostPacket::SetSurfelStyle {
                    outline: Some(true),
                    lod_bias: 1.0,
                    use_compute_skin: false,
                },
                "setSurfelStyle",
            ),
        ];
        let protocol = include_str!("../../../packages/protocol/src/index.ts");
        for (pkt, expected_cmd) in samples {
            assert!(protocol.contains(&format!("cmd: '{expected_cmd}'")));
            let v: serde_json::Value = serde_json::to_value(&pkt).unwrap();
            assert_eq!(v["cmd"].as_str(), Some(expected_cmd));
        }

        let events = vec![
            (
                EngineEvent::Ready {
                    bundle_id: "b".into(),
                    chunks: 1,
                    bricks: 2,
                    actors: 3,
                },
                "ready",
            ),
            (
                EngineEvent::DirectorCueChanged {
                    cue_id: "c".into(),
                    active: true,
                },
                "directorCueChanged",
            ),
            (
                EngineEvent::PresetReached { id: "p".into() },
                "presetReached",
            ),
            (
                EngineEvent::ClipMarker {
                    actor_id: "a".into(),
                    clip_id: "wave".into(),
                    name: "accent".into(),
                    clip_time_ms: 120,
                    clock_ms: 120,
                    direction: 1,
                    sequence_index: Some(0),
                    at_ms: 120.0,
                },
                "clipMarker",
            ),
            (
                EngineEvent::ClipEnded {
                    actor_id: "a".into(),
                    clip_id: "wave".into(),
                    clock_ms: 500,
                    sequence_index: Some(0),
                    next_clip_id: Some("idle".into()),
                    at_ms: 500.0,
                },
                "clipEnded",
            ),
            (
                EngineEvent::ContactChanged {
                    contact_index: 0,
                    source_id: "tool".into(),
                    target_id: "sensor".into(),
                    actor_id: "door".into(),
                    active: true,
                    at_ms: 200,
                },
                "contactChanged",
            ),
            (EngineEvent::AnimationOverflow, "animationOverflow"),
        ];
        for (ev, expected) in events {
            assert!(protocol.contains(&format!("event: '{expected}'")));
            let v: serde_json::Value = serde_json::to_value(&ev).unwrap();
            assert_eq!(v["event"].as_str(), Some(expected));
        }

        // Verify TypeScript-protocol JSON payloads deserialize cleanly into the new HostPacket variants.
        let sm_json = r#"{
            "cmd": "setAgentStateMachine",
            "spec": {
                "default_state": "idle",
                "rules": [
                    { "state": "coding", "clip_id": "work_typing", "transition_ms": 220.0, "motion_boost": 1.4 }
                ],
                "secondary_motion": {
                    "breathing_amp": 0.4,
                    "breathing_hz": 0.5,
                    "sway_amp_rad": 0.04,
                    "sway_hz": 0.35,
                    "squash_strength": 0.03,
                    "blink_interval_ms": 2800
                }
            }
        }"#;
        let parsed_sm: HostPacket = serde_json::from_str(sm_json).unwrap();
        assert!(matches!(parsed_sm, HostPacket::SetAgentStateMachine { .. }));

        let emo_json = r#"{"cmd":"setEmotion","actor_id":"*","emotion":"love","intensity":0.9}"#;
        let parsed_emo: HostPacket = serde_json::from_str(emo_json).unwrap();
        assert!(matches!(parsed_emo, HostPacket::SetEmotion { .. }));

        let param_json = r#"{"cmd":"setAgentParam","actor_id":"pet_0","name":"mood","value":1.0}"#;
        let parsed_param: HostPacket = serde_json::from_str(param_json).unwrap();
        assert!(matches!(parsed_param, HostPacket::SetAgentParam { .. }));
    }
}
