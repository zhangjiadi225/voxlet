import type { WasmAuthoringOutput, WasmAuthoringSession } from './authoring.js';

import type { VoxletAgentState } from './control.js';

export interface VoxletAgentStateRule {
  state: VoxletAgentState;
  clip_id: string;
  transition_ms: number;
  motion_boost: number;
}

export interface VoxletSecondaryMotionSpec {
  breathing_amp: number;
  breathing_hz: number;
  sway_amp_rad: number;
  sway_hz: number;
  squash_strength: number;
  blink_interval_ms: number;
}

export interface VoxletAgentStateMachineSpec {
  default_state: VoxletAgentState;
  rules: VoxletAgentStateRule[];
  secondary_motion: VoxletSecondaryMotionSpec;
}

export type VoxletParticleMotion = 'eclipse' | 'transit' | 'ripple' | 'wind' | 'sand' | 'levitate' | 'scan' | 'breathe';

/** World units, seconds, signed Z gravity, and a cone half-angle in radians. */
export interface VoxletParticleParams {
  origin: [number, number, number];
  speed: number;
  spread: number;
  lifetime_sec: number;
  gravity: number;
  size: number;
  color_rgba: [number, number, number, number];
  end_color_rgba: [number, number, number, number];
  emissive: number;
  drag: number;
  bounce: number;
}

/** Local transform override on a named joint and its descendants. Shares the actor's clock. */
export interface VoxletActorPoseLayer {
  root_bone_id: string;
  clip_id: string;
  /** 0 keeps the base pose. 1 replaces the targeted local transforms. */
  weight: number;
}

/** A subtree with its own origin on the scene clock, independent of base clip changes. */
export interface VoxletTimedPoseLayer extends VoxletActorPoseLayer {
  /** Omit to continue the same root and clip, or start a new layer now. */
  start_ms?: number;
}

/** An additive, damped rotation around a joint-local axis. */
export interface VoxletJointSpring {
  bone_id: string;
  axis: [number, number, number];
  rest_deg: number;
  initial_deg: number;
  max_deg: number;
  frequency_hz: number;
  damping_ratio: number;
  velocity_deg_s?: number;
  /** Omit to trigger at the current scene time. */
  start_ms?: number;
}

/** Exact time in a logical action, independent of camera and frame cadence. */
export interface VoxletClipMarker {
  name: string;
  time_ms: number;
}

/**
 * Typed host commands shared by the web and mobile SDKs.
 * The protocol contract test checks command names against `voxlet_sim::packet`.
 */
export type VoxletHostPacket =
  | { cmd: 'setNightBlend'; value: number }
  | ({ cmd: 'setCamera' } & VoxletCamera)
  | { cmd: 'panCamera'; dx: number; dy: number }
  | { cmd: 'zoomCamera'; factor: number }
  | { cmd: 'orbitCamera'; dyaw: number; dpitch: number }
  | { cmd: 'selectPreset'; id: string }
  | { cmd: 'setTourPlaying'; playing: boolean }
  | { cmd: 'setPaused'; paused: boolean }
  /** Signed speed, magnitude clamped to 0.1–6. Reverse requires a stationary cast. */
  | { cmd: 'setTimeScale'; scale: number }
  | { cmd: 'seekTimeMs'; time_ms: number }
  /** Move the scene clock. Include a sync group (or '*' for all stationary actors) to sample current clips with authored offsets. */
  | { cmd: 'seekTimeline'; time_ms: number; group?: string }
  | { cmd: 'playActorClip'; actor_id: string; clip_id: string }
  /** One layer per actor. Explicit null clears it without restarting playback. */
  | { cmd: 'setActorPoseLayer'; actor_id: string; layer: VoxletActorPoseLayer | null }
  /** Replace all overlays on one actor. Roots must be disjoint. An empty list clears them. */
  | { cmd: 'setActorPoseLayers'; actor_id: string; layers: VoxletTimedPoseLayer[] }
  | { cmd: 'setActorJointSprings'; actor_id: string; joints: VoxletJointSpring[] }
  /** Null removes this instance's track. An empty track subscribes to completion only. */
  | { cmd: 'setClipMarkers'; actor_id: string; clip_id: string; markers: VoxletClipMarker[] | null }
  /** Intermediate clips play one period, then the final clip retains its native loop mode. */
  | { cmd: 'playActorSequence'; actor_id: string; clips: string[]; priority?: number }
  /** Exact clip time for a single actor. Unlike seekTimeMs this does not reset the scene. */
  | { cmd: 'seekActorTimeMs'; actor_id: string; clip_id: string; time_ms: number }
  /** Spawn a fresh stationary instance. Does not copy the template's live state. */
  | { cmd: 'spawnActor'; actor_id: string; template_id: string; position: [number, number, number]; yaw: number }
  | { cmd: 'despawnActor'; actor_id: string }
  /** Absolute world position and yaw in radians for one stationary instance. */
  | { cmd: 'setActorTransform'; actor_id: string; position: [number, number, number]; yaw: number; scale?: number; duration_ms?: number }
  | { cmd: 'resetActorTransform'; actor_id: string }
  | {
      cmd: 'seekActorClip';
      actor_id: string;
      clip_id: string;
      progress: number;
      frame_index?: number | null;
    }
  /** One preview per actor. Absolute parent-local [x,y,z,w], including rest rotation.
   * Send null for the same bone to clear. Playback and seek commands clear it too. */
  | {
      cmd: 'setBonePreview';
      actor_id: string;
      bone_id: string;
      rotation_quat: [number, number, number, number] | null;
    }
  /** Replace a view-relative bone driver's rotation at one authored azimuth key.
   * Shares the actor's preview slot. Send null for the same key to clear. */
  | {
      cmd: 'setViewRotationPreview';
      actor_id: string;
      driver_id: string;
      input_deg: number;
      rotation_quat: [number, number, number, number] | null;
    }
  | ({ cmd: 'setParticleEmitter'; enabled: boolean; rate: number } & VoxletParticleParams)
  | ({ cmd: 'spawnParticleBurst'; count: number } & VoxletParticleParams)
  | { cmd: 'setShatter'; amount: number }
  | { cmd: 'triggerShatter' }
  | { cmd: 'setImplode'; amount: number }
  | { cmd: 'triggerImplode' }
  | { cmd: 'playActorParticles'; actor_id: string; motion: VoxletParticleMotion; duration_ms: number }
  | { cmd: 'setActorParticles'; actor_id: string; motion: VoxletParticleMotion; progress: number }
  | { cmd: 'setPixelUpscale'; upscale: number }
  | {
      cmd: 'setTransitionConfig';
      p1x: number;
      p1y: number;
      p2x: number;
      p2y: number;
      duration_ms: number;
      subframe_smooth: boolean;
      clip_morph: boolean;
      arc_strength: number;
    }
  | { cmd: 'setAgentState'; actor_id: string; state: VoxletAgentState }
  | { cmd: 'setLookAt'; actor_id: string; x: number; y: number }
  | { cmd: 'setAudioLevel'; actor_id: string; level: number }
  | {
      cmd: 'setSpeechBubble';
      actor_id: string;
      text: string;
      emoji?: string | null;
      duration_ms: number;
    }
  | {
      cmd: 'setRenderStyle';
      transparent_bg: boolean;
      parallax_strength: number;
      dof_strength: number;
      sprite_lighting: number;
    }
  | { cmd: 'setSecondaryMotion'; enabled: boolean; breathing_amp: number; sway_amp: number }
  | { cmd: 'pointerInteract'; actor_id: string; dx: number; dy: number; impulse: boolean }
  | { cmd: 'setAgentStateMachine'; spec: VoxletAgentStateMachineSpec }
  | { cmd: 'setEmotion'; actor_id: string; emotion: string; intensity: number }
  | { cmd: 'setAgentParam'; actor_id: string; name: string; value: number }
  | { cmd: 'clearAgentParam'; actor_id: string; name: string }
  | { cmd: 'setSocketPart'; actor_id: string; socket_id: string; part_id: string | null }
  | { cmd: 'clearSocketPart'; actor_id: string; socket_id: string }
  /** One actor's dense-voxel materials. An empty array restores authored pairs. */
  | { cmd: 'setActorPalette'; actor_id: string; remap: [number, number][] }
  | {
      cmd: 'setSurfelStyle';
      outline?: boolean | null;
      lod_bias: number;
      use_compute_skin: boolean;
    };

export interface VoxletParticleFieldState {
  layer_id: string;
  amount: number;
  origin_px: [number, number];
  displacement_px: number;
  radius_px: number;
  start_pts: number;
  seed: number;
  effect: 'burst' | 'disturb' | 'vortex' | 'reform';
}

export type VoxletMediaPacket =
  | { cmd: 'seekMediaFrame'; frame_id: number }
  | {
      cmd: 'setLayerTransform';
      layer_id: string;
      transform_2d: [number, number, number, number, number, number];
      opacity: number;
    }
  | { cmd: 'setLayerVisible'; layer_id: string; visible: boolean }
  | { cmd: 'setParticleField'; field: VoxletParticleFieldState }
  | {
      cmd: 'restoreReconstruction';
      mode?: 'layers_linear' | 'source_reference' | 'dense_particle_field';
    };

export type VoxletRuntimePacket = VoxletHostPacket | VoxletMediaPacket;

export type VoxletEngineEvent =
  | { event: 'ready'; bundle_id: string; chunks: number; bricks: number; actors: number }
  | { event: 'directorCueChanged'; cue_id: string; active: boolean }
  | {
      event: 'contactChanged';
      contact_index: number;
      source_id: string;
      target_id: string;
      actor_id: string;
      active: boolean;
      at_ms: number;
    }
  | { event: 'presetReached'; id: string }
  | {
      event: 'clipMarker';
      actor_id: string;
      clip_id: string;
      name: string;
      clip_time_ms: number;
      clock_ms: number;
      direction: 1 | -1;
      sequence_index: number | null;
      at_ms: number;
    }
  | {
      event: 'clipEnded';
      actor_id: string;
      clip_id: string;
      clock_ms: number;
      sequence_index: number | null;
      next_clip_id: string | null;
      at_ms: number;
    }
  | { event: 'animationOverflow' };

export interface VoxletInspectionClip {
  id: string;
  loopMode?: 'Loop' | 'Once' | 'Hold' | 'PingPong';
  durationMs: number;
  frameCount: number;
  startFrame: number;
  keyframeIndices: number[];
  /** Drawing times for the inspected rig, in clip order. */
  keyframeTimesMs?: number[];
}

export interface VoxletActorSummary {
  id: string;
  rigId: string;
  roleTag: string;
  /** True when the host may set an absolute position and yaw. */
  controllable?: boolean;
  syncGroup?: string | null;
  phaseMs?: number;
  initialClipId?: string;
  spawned?: boolean;
  clipCount: number;
  clips: VoxletInspectionClip[];
  hasCard?: boolean;
  /** Independent drawings share this source canvas, in pixels. */
  layerCanvas?: [number, number] | null;
  surfaces?: VoxletSurfaceSummary[];
}

/** Replaces a temporary adjustment. Omit frame/hidden to follow the clip. */
export interface VoxletLayerOverride {
  /** Canvas pixels, right and down positive. */
  dx?: number;
  dy?: number;
  /** Clockwise degrees about this part's pivot. */
  angle?: number;
  scale?: number;
  /** Zero-based drawing index. */
  frame?: number;
  hidden?: boolean;
  /** Offset the center of the drawing in pixels. The outer edges remain fixed. */
  bend?: [number, number];
}

/** Transform offsets are relative to the animated pose. Frame and hidden are effective values. */
export interface VoxletLayerInfo extends Required<Omit<VoxletLayerOverride, 'bend'>> {
  bend?: [number, number];
  mask?: string | null;
  maskOnly?: boolean;
  part: string;
  parent: string | null;
  pivot: [number, number];
  frames: number;
  frameOverride: number | null;
  hiddenOverride: boolean | null;
}

/** A null hit is a valid miss in the last submitted live 2D drawing. */
export type VoxletLiveLayerPick =
  | {
      ok: true;
      loadGeneration: number;
      frameId: number;
      hasLiveLayers: boolean;
      hit: {
        actorId: string;
        part: string;
        frame: number;
        /** Rig drawing and row-major source canvas ID of a contributing particle.
         * Older engines provide only the continuous pointer coordinates. */
        particle?: { rigId: string; part: string; frame: number; id: number };
        /** Original drawing canvas coordinates, top-left origin, positive Y down. */
        local: [number, number];
      } | null;
    }
  | { ok: false; reason: 'unavailable' | 'invalidResponse' | 'noScene' | 'noFrame' | 'staleSample' | 'invalidPoint' };

/** Local cursor neighbourhood, in normalized canvas coordinates with top-left origin. */
export type VoxletLiveLayerRegions =
  | { ok: true; loadGeneration: number; frameId: number; hasLiveLayers: boolean;
      regions: [number, number, number, number][] }
  | Extract<VoxletLiveLayerPick, { ok: false }>;

/** Stored geometry, independent of the current animation sample. */
export interface VoxletSurfaceSummary {
  id: string;
  pointCount: number;
  skinned: boolean;
  rootBoneId: string | null;
  jointCount: number;
  vramBytes: number;
  lodTiers: number;
  outlineEnabled: boolean;
}

export interface VoxletSceneStats {
  chunks: number;
  bricks: number;
  cards: number;
  surfels?: number;
  surfelPoints?: number;
  surfelVramBytes?: number;
  surfelSkinned?: boolean;
  surfelOutline?: boolean;
  actors: number;
  totalFrames: number;
  bundleBytes: number;
}

export interface VoxletSpeechBubble {
  actor_id: string;
  text: string;
  emoji?: string | null;
  remaining_ms: number;
  world_pos: [number, number, number];
  /** Normalized `[0..1]` horizontal screen anchor (`0` = left, `1` = right). */
  screen_x?: number;
  /** Normalized `[0..1]` vertical screen anchor (`0` = top, `1` = bottom). */
  screen_y?: number;
  /** True when `text` contains non-ASCII glyphs (e.g. CJK/Unicode) that benefit from host HTML/native rendering. */
  has_non_ascii?: boolean;
}

export interface VoxletEmotionBurst {
  actor_id: string;
  emotion: string;
  progress: number;
  intensity: number;
  world_pos: [number, number, number];
}

export type VoxletAspectPreset = 'landscape16x9' | 'portrait9x16' | 'square1x1' | 'custom';

export type VoxletStoryboardEventKind =
  | { kind: 'play_clip'; actor_id: string; clip_id: string }
  | { kind: 'camera_preset'; id: string }
  | { kind: 'night_blend'; value: number }
  | { kind: 'pixel_upscale'; upscale: number }
  | { kind: 'agent_state'; actor_id: string; state: VoxletAgentState }
  | {
      kind: 'speech_bubble';
      actor_id: string;
      text: string;
      emoji?: string | null;
      duration_ms: number;
    }
  | { kind: 'trigger_shatter' }
  | { kind: 'trigger_implode' }
  | { kind: 'play_actor_particles'; actor_id: string; motion: VoxletParticleMotion; duration_ms: number }
  | { kind: 'set_shatter'; amount: number }
  | {
      kind: 'cross_form_morph';
      target_bundle_path: string;
      duration_ms: number;
      style: number;
    }
  | {
      kind: 'set_socket_part';
      actor_id: string;
      socket_id: string;
      part_id?: string | null;
    }
  | ({ kind: 'spawn_particle_burst'; count: number } & VoxletParticleParams)
  | ({ kind: 'set_particle_emitter'; enabled: boolean; rate: number } & VoxletParticleParams)
  | {
      kind: 'set_render_style';
      transparent_bg: boolean;
      parallax_strength?: number;
      dof_strength?: number;
      sprite_lighting?: number;
    }
  | {
      kind: 'set_emotion';
      actor_id: string;
      emotion: string;
      intensity: number;
    };

export interface VoxletStoryboardEvent {
  time_ms: number;
  event: VoxletStoryboardEventKind;
}

export interface VoxletStoryboardSequence {
  id: string;
  title: string;
  fps: number;
  duration_ms: number;
  aspect: VoxletAspectPreset;
  transparent_bg: boolean;
  events: VoxletStoryboardEvent[];
}

export interface VoxletSocketPartOption {
  id: string;
  label: string;
}

export interface VoxletSocketMeta {
  id: string;
  label: string;
  boneId: string;
  category: string;
  activePartId: string | null;
  /** True even for a deliberately empty slot. False means follow the rig. */
  explicit?: boolean;
  defaultPartId?: string | null;
  options: VoxletSocketPartOption[];
}

export interface VoxletCamera {
  target: [number, number, number];
  yaw_rad: number;
  pitch_rad: number;
  ortho_height_voxels: number;
}

export interface VoxletActorPalette {
  /** Valid solid materials. Used indices appear in this rig's bricks or its accessory options. */
  slots: { index: number; rgba: [number, number, number, number]; emissive: number; used: boolean }[];
  defaults: [number, number][];
  overrides: [number, number][];
}

/** Explicit actor inputs from one scene generation, without changing the inspection target.
 * Inherited properties and actors without edits are omitted. */
export interface VoxletActorOverrides {
  loadGeneration: number;
  actors: {
    actorId: string;
    clipId: string | null;
    timeMs: number;
    equipment: Record<string, string | null>;
    palette: VoxletActorPalette['overrides'];
    params: Record<string, number>;
    layers: Record<string, VoxletLayerOverride>;
  }[];
}

export interface VoxletInspectionMeta {
  timeline?: { timeMs: number; scale: number; paused: boolean; tour: boolean };
  camera?: VoxletCamera;
  /** Selected preset while the displayed camera glides. A manual adjustment clears it. */
  cameraGoal?: VoxletCamera | null;
  bundleId: string;
  loadGeneration?: number;
  title: string;
  cardWidth: number;
  cardHeight: number;
  totalFrames: number;
  actorId: string;
  hasCard?: boolean;
  surfaces?: VoxletSurfaceSummary[];
  /** Scene-wide counts: unique stored assets and their uses across all actor instances. */
  uniquePointCount?: number;
  instancePointCount?: number;
  clips: VoxletInspectionClip[];
  frameDeltas: number[];
  actors?: VoxletActorSummary[];
  sceneStats?: VoxletSceneStats;
  cardCodec?: string;
  cardPaletteColors?: number;
  sockets?: VoxletSocketMeta[];
  materialPalette?: VoxletActorPalette | null;
  resolvedParams?: VoxletResolvedParamValue[];
  cameraPresets?: { id: string; name: string }[];
}

export interface VoxletParticleColor {
  hex: string;
  r: number;
  g: number;
  b: number;
  count: number;
  pct: number;
}

export interface VoxletParticleSample {
  idx: number;
  x: number;
  y: number;
  r: number;
  g: number;
  b: number;
  a: number;
  hex: string;
}

export interface VoxletFrameParticles {
  kind?: 'card' | 'surfel';
  width: number;
  height: number;
  totalCells: number;
  activeCount: number;
  coveragePct: number;
  bbox: [number, number, number, number];
  centroid: [number, number];
  deltaFromPrev: number;
  dominantColors: VoxletParticleColor[];
  sampleParticles: VoxletParticleSample[];
  vramBytes?: number;
  skinned?: boolean;
  lodTiers?: number;
  outlineEnabled?: boolean;
}

export interface VoxletPlaybackTelemetry {
  actorId: string;
  loadGeneration?: number;
  sampleId?: number;
  requestedClipId?: string;
  resolvedClipId?: string | null;
  /** Clip controlling time and seeks when a directional variant supplies the drawings. */
  clockClipId?: string | null;
  sceneTimeMs?: number;
  requestedTimeMs?: number;
  sampledTimeMs?: number;
  direction?: 1 | -1;
  transition?: { fromClipId: string; toClipId: string; weight: number } | null;
  clipId: string;
  durationMs: number;
  progress: number;
  clipClockMs: number;
  localFrameIdx: number;
  frameCount: number;
  globalFrameIdx: number;
  prevFrameIdx: number;
  frameBlend: number;
  morphActive: boolean;
  paused: boolean;
  timeScale: number;
  shatterAmount: number;
  shatterMode: number;
  actorParticles?: { motion: VoxletParticleMotion; progress: number; held: boolean } | null;
  particles: VoxletFrameParticles | null;
}

type PosePosition = [number, number, number];

export interface VoxletParamDiagnostic {
  param: string;
  reason: string;
  rejected_value: number | null;
}

export interface VoxletResolvedParamValue {
  id: string;
  value: number;
  min?: number;
  max?: number;
  allow_host?: boolean;
  kind?: 'scalar' | 'bool' | 'discrete';
  source: 'default' | 'action_track' | 'interaction' | 'host_override';
}

export interface VoxletViewPoseRequest extends VoxletCamera {
  view_id: string;
  camera_version: number;
  parallax_strength?: number;
  lod_bias?: number;
}

export interface VoxletViewDriverDiag {
  driver_id: string;
  reference_bone: string;
  azimuth_deg: number | null;
  neighbors: [number, number] | null;
  blend_weight: number | null;
  coverage: { kind: 'covered' } | { kind: 'uncovered'; reason: string };
}

export interface VoxletRuntimeCapabilities {
  runtimeActors?: boolean;
  actorControl?: boolean;
  actorPoseLayers?: boolean;
  actorJointSprings?: boolean;
  sessionEdits?: boolean;
  layerMasks?: boolean;
  layerBend?: boolean;
  liveLayerPicking?: boolean;
  liveLayerHitRegions?: boolean;
  animationEvents?: boolean;
  observedFrames?: boolean;
  effectTimeline?: boolean;
  rigDrivers: boolean;
  sparseMorph: boolean;
  discreteAppearance: boolean;
  poseReadback: boolean;
  viewPoseReadback: boolean;
  /** Optional to keep older playback-only bridges compatible. Missing means unavailable. */
  captureTake?: boolean;
  replayTake?: boolean;
  rigDriverExport?: boolean;
  sparseMorphExport?: boolean;
  bridgeNote?: string;
}

/** Require a complete round trip on the intended destination before enabling export. */
export function supportsVoxletExport(
  target: VoxletRuntimeCapabilities | null | undefined,
  feature: 'rigDrivers' | 'sparseMorph'
): boolean {
  return target?.poseReadback === true && target.viewPoseReadback === true &&
    target.captureTake === true && target.replayTake === true &&
    target.rigDrivers === true && target.rigDriverExport === true &&
    (feature === 'rigDrivers' || (target.sparseMorph === true && target.sparseMorphExport === true));
}

/** Persisted replay input for one actor. timeMs is the unwrapped clip clock,
 * including fractional milliseconds, so a loop or reverse leg survives a reload. */
export interface VoxletTake {
  clip: string;
  timeMs: number;
  camera: VoxletCamera;
  overrides: Record<string, number>;
  variant: string | null;
  actorId?: string;
  frameTimeMs?: number;
  lodBias?: number;
  parallaxStrength?: number;
  secondaryMotion?: boolean;
  /** Absolute stationary placement at capture. Absent restores the authored root. */
  placement?: { position: [number, number, number]; yaw: number; scale: number };
  poseLayer?: VoxletActorPoseLayer;
  /** Mutually exclusive with poseLayer. Captures always resolve the scene origin. */
  poseLayers?: Required<VoxletTimedPoseLayer>[];
  jointSprings?: Required<VoxletJointSpring>[];
  /** Sub-millisecond remainder for continuing a captured scene clock. */
  frameRemainderMs?: number;
}

export type VoxletTakeResult =
  | { ok: true; take: VoxletTake; pose: VoxletActorPose }
  | { ok: false; reason: string };

/** Trusted host edits. Each request is scoped to one separately supplied actor. */
export type VoxletSessionEdit =
  | { cmd: 'setActorPoseLayers'; layers: VoxletTimedPoseLayer[] }
  | { cmd: 'setActorJointSprings'; joints: VoxletJointSpring[] }
  | { cmd: 'setLayerFrame'; part: string; frame: number | null };

export type VoxletSessionEditResult =
  | { ok: true; cursor: string; actorId: string; timeMs: number; edit: VoxletSessionEdit }
  | { ok: false; reason: string };

export type VoxletSessionEditRequest = {
  op: 'checkSessionEdit' | 'applySessionEdit';
  cursor: string;
  actorId: string;
  edit: VoxletSessionEdit;
};

export type VoxletInspectionRequest =
  | { op: 'capabilities' }
  | { op: 'actorPose' | 'captureTake'; actorId: string; surfaceId?: string }
  | { op: 'actorPoseForView'; actorId: string; surfaceId?: string; view?: VoxletViewPoseRequest }
  | { op: 'replayTake'; actorId: string; surfaceId?: string; take: VoxletTake };

/** World-space joints and controls from one completed frame, without geometry inspection. */
export interface VoxletActorJoints {
  actorId: string;
  loadGeneration: number;
  sampleId: number;
  bones: Array<{ id: string; world: PosePosition }>;
  resolvedParams?: VoxletResolvedParamValue[];
}

/** CPU observation of evaluated point centers, independent of camera occlusion. */
export interface VoxletActorPose {
  ok: true;
  actorId: string;
  loadGeneration: number;
  sampleId: number;
  sampledTimeMs: number;
  requestedTimeMs?: number;
  frameTimeMs?: number;
  requestedClipId?: string;
  resolvedClipId?: string;
  camera?: VoxletCamera;
  transition?: VoxletPlaybackTelemetry['transition'];
  morphWeights?: Array<{ surfaceId: string; target: string; weight: number }>;
  scope?: 'world' | 'view';
  viewId?: string | null;
  cameraVersion?: number | null;
  paramVersion?: number;
  resolvedParams?: VoxletResolvedParamValue[];
  paramDiagnostics?: VoxletParamDiagnostic[];
  viewDiagnostics?: VoxletViewDriverDiag[];
  variantClip?: string | null;
  variantBasis?: string | null;
  hiddenBones?: string[];
  /** Empty for all surfaces bound to the actor. */
  surfaceId: string;
  transformedPointCount: number;
  previousTimeMs: number | null;
  /** World displacement averaged over the returned sample, when comparable. */
  meanDisplacement: number | null;
  bounds: [PosePosition, PosePosition] | null;
  /** Local positions are relative to the actor root. */
  bones: Array<{ id: string; world: PosePosition; local: PosePosition }>;
  sockets: Array<{ id: string; world: PosePosition }>;
  samples: Array<{ surfaceId: string; index: number; world: PosePosition }>;
  ik: Array<{ id: string; root: PosePosition; mid: PosePosition; end: PosePosition }>;
}

export type VoxletPoseResult =
  | VoxletActorPose
  | {
      ok: false;
      reason: 'noScene' | 'unknownActor' | 'noSample' | 'noActiveClip' | 'unknownSurface'
        | 'invalidBinding' | 'unsupported' | 'staleSample' | 'invalidResponse';
      actorId?: string;
      surfaceId?: string;
      loadGeneration?: number;
    };

export type VoxletPoint3 = [number, number, number];

/** Camera and poses evaluated together. A preview ID cannot identify a committed draw. */
export interface VoxletObservedFrame {
  /** CPU-only observation. Use resize() to supply a virtual viewport. */
  headless?: boolean;
  /** Speculative output used by isolated export stages. */
  preview?: boolean;
  loadGeneration: number;
  frameId: number;
  timeMs: number;
  projection: number[];
  inverseProjection: number[];
  actors: {
    id: string;
    position: VoxletPoint3;
    clip: string | null;
    progress: number;
    resolvedParams?: VoxletResolvedParamValue[];
    bones: { id: string; position: VoxletPoint3 }[];
    sockets: {
      id: string;
      /** Visible anchor, after view-dependent joint drivers. */
      position: VoxletPoint3;
      /** Contact anchor before view-dependent offsets. */
      logicalPosition: VoxletPoint3;
      /** Column-major world transform before applying the attached visual. */
      worldFromSocket: number[];
    }[];
    /** Target frame indices for the submitted cards, including active blends. */
    cards: number[];
  }[];
}

export interface WasmVoxletEngineInstance {
  loadVxc(bytes: Uint8Array): void;
  /** Clear geometry and cues before rendering an independent particle pass. */
  loadEmptyStage?(): void;
  morphToVxc?(bytes: Uint8Array, durationMs: number, style: number): void;
  setPixelUpscale?(upscale: number): void;
  setRawSurfelColor?(enabled: boolean): void;
  setSurfelSampling?(detail?: 'full' | 'coarse', particleBudget?: number): void;
  sendPacket(jsonPacket: string): void;
  resize(width: number, height: number): void;
  stepAndRender(dtMs: number): string | undefined | null;
  stepDeterministic?(dtMs: number): string | undefined | null;
  stepObserved?(dtMs: number, compose?: (frameJson: string) => Float32Array): string;
  /** Consume one recorded interval on a dedicated stage. Return the events as
   * a JSON array. The renderer can omit this intermediate presentation. */
  advanceSession?(dtMs: number): string;
  /** Sample on an isolated export stage. JSON null requests full replay fallback. */
  previewObserved?(dtMs: number): string;
  /** Tracks consumed presentations and effect changes independent of the actor cursor. */
  sessionRevision?(): number;
  /** Validate one effect's bindings without a renderer or changing the timeline. */
  checkEffectCommand?(json: string): void;
  setViewEffects?(instances: Float32Array): void;
  sendEffectCommand?(json: string): void;
  /** Map a fixed plane's top-left UVs to source UVs. Pass the first eight
   * row-major entries of a 3x3 homography (last entry = 1), or an empty
   * array to clear. Shared by instances of the card until bundle replacement. */
  setCardUvProjection?(cardId: string, coefficients: Float32Array): void;
  getInspectionMetaJson?(): string;
  getActorOverridesJson?(): string;
  /** Original, unposed layer cel in straight RGBA8 at layerCanvas size. Empty on a missing frame. */
  getLayerFrameRgba?(actorId: string, part: string, frame: number): Uint8Array;
  getLiveLayersJson?(actorId: string): string;
  setLayerOverrideJson?(actorId: string, part: string, editJson: string): void;
  getPlaybackTelemetryJson?(): string;
  getPerformanceJson?(): string;
  getActorJointsJson?(actorId: string): string | undefined;
  getActorPoseJson?(actorId: string, surfaceId: string): string;
  getActorPoseForViewJson?(actorId: string, surfaceId: string, viewJson: string): string;
  getRuntimeCapabilitiesJson?(): string;
  inspectJson?(requestJson: string): string;
  resetPoseComparison?(): void;
  getFrameRgba?(frameIndex: number): Uint8Array;
  getFrameParticlesJson?(frameIndex: number): string;
  setInspectActor?(actorId: string): void;
  pickActorAt?(ndcX: number, ndcY: number, aspect: number): string | undefined | null;
  pickNonLayeredActorAt?(ndcX: number, ndcY: number, aspect: number): string | undefined | null;
  pickLiveLayerAtJson?(ndcX: number, ndcY: number): string;
  getSpeechBubblesJson?(): string;
  free?(): void;
}

export interface WasmVoxletModule {
  WasmVoxletCompositor?: {
    createOnCanvas(canvas: HTMLCanvasElement): Promise<{
      uploadGrid(id: number, width: number, height: number, rgba: Uint8Array): void;
      capture(id: number, surface: HTMLCanvasElement): void;
      remove(id: number): void;
      draw(width: number, height: number, quads: Float32Array): boolean;
      free(): void;
    }>;
  };
  sceneCompilerVersion?(): string;
  authorEntity?(requestJson: string): WasmAuthoringOutput;
  createAuthoringSession?(): WasmAuthoringSession;
  default?: (wasmUrl?: string | URL) => Promise<unknown>;
  convertImageToVxc?(imageBytes: Uint8Array, configJson: string): Uint8Array;
  convertMeshToVxc?(glbBytes: Uint8Array, id: string, resolution: number): Uint8Array;
  convertMeshToSurfelVxc?(
    glbBytes: Uint8Array,
    id: string,
    resolution: number,
    outlineEnabled: boolean,
    retargetPresets?: boolean
  ): Uint8Array;
  WasmVoxletEngine: {
    createHeadless?(): WasmVoxletEngineInstance;
    createOnCanvas(
      canvas: HTMLCanvasElement,
      pixelUpscale: number
    ): Promise<WasmVoxletEngineInstance>;
  };
}

export interface VoxletPixelGridClip {
  id: string;
  start_frame: number;
  end_frame_incl: number;
  fps?: number;
  /** Repeats by default. Set false to hold the last frame after playback. */
  looped?: boolean;
}

/** Pixel sprite recipe for local compilation without an input image. */
export interface VoxletPixelGridRecipe {
  id?: string;
  world_height_voxels?: number;
  fps?: number;
  mirror_x?: boolean;
  mirror_center_overlap?: boolean;
  auto_outline?: string;
  padding?: number;
  indexed_delta?: boolean;
  palette: Record<string, string>;
  frames: string[][];
  clips?: VoxletPixelGridClip[];
}

export interface VoxletBundleActorInfo {
  id: string;
  rig_id: string;
  active_clip: string;
  sync_group?: string | null;
  phase_ms?: number;
  clips: string[];
  sockets: Array<{
    id: string;
    label: string;
    category: string;
    default_part_id: string | null;
    options: string[];
  }>;
}

export interface VoxletBundleSummary {
  bundle_id: string;
  title: string;
  file_bytes: number;
  actors: VoxletBundleActorInfo[];
  camera_presets: string[];
  counts: {
    actors: number;
    bricks: number;
    cards: number;
    card_frames: number;
    surfels: number;
    surfel_points: number;
  };
}

export interface VoxletCompileResult {
  ok: true;
  op: 'craft_pixel' | 'convert_image' | 'convert_mesh';
  id: string;
  out_vxc_path: string;
  vxc_bytes: number;
  frame_count?: number;
  frame_size?: [number, number];
  clip_ids?: string[];
  dims?: [number, number, number];
  active_voxels?: number;
  /** Present when `posterPngPath` was requested (crisp transparent CPU-rendered thumbnail for list avatars). */
  poster_png_path?: string | null;
  poster_size?: [number, number] | null;
  summary: VoxletBundleSummary;
}

export interface VoxletValidateResult {
  ok: true;
  op: 'validate_bundle';
  vxc_path: string;
  valid: boolean;
  errors: string[];
  warnings: string[];
}

export * from './tools.js';
export * from './control.js';
export * from './effects.js';
export * from './livePicking.js';
export * from './authoring.js';
export * from './authoringSession.js';

export function encodeVoxletPacket(packet: VoxletRuntimePacket): string {
  return JSON.stringify(packet);
}

export function decodeVoxletEvents(rawJson: string): VoxletEngineEvent[] {
  try {
    const parsed = JSON.parse(rawJson);
    return Array.isArray(parsed) ? (parsed as VoxletEngineEvent[]) : [];
  } catch {
    return [];
  }
}
