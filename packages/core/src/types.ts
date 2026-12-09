export type SemanticColorSlot = 'o' | 'b' | 's' | 'h' | 'a' | 'e';
export type PixelCell = '.' | SemanticColorSlot;
export type ThemeMode = 'light' | 'dark';
export type RenderMode = 'stack' | 'flat';
export type LodTier = 'micro' | 'standard' | 'stage';

export type EasingName =
  | 'linear'
  | 'easeInOutSine'
  | 'easeOutCubic'
  | 'easeInOutCubic'
  | 'easeOutBack';

export type EasingFunction = (t: number) => number;

export type EasingSpec =
  | EasingName
  | { type: 'cubic-bezier'; x1: number; y1: number; x2: number; y2: number }
  | { type: 'step'; steps: number }
  | (string & {});

export type ExpressionKind =
  | 'neutral'
  | 'happy'
  | 'alert'
  | 'dizzy'
  | 'focused'
  | 'laser'
  | 'sleepy';

export type PropKind = 'search' | 'code' | null;
export type SemanticTone = 'primary' | 'info' | 'success' | 'warning' | 'error' | 'accent';

export interface VoxelViews {
  front: string[];
  back: string[];
  side: string[];
  top: string[];
}

export interface VoxelDimensions {
  width: number;
  depth: number;
  height: number;
}

export type FlexiblePalette = Record<string, string>;

export type VoxelSource =
  | {
      kind: 'ortho-views';
      views: VoxelViews;
      palette?: FlexiblePalette;
    }
  | {
      kind: 'indexed-slices';
      dimensions: VoxelDimensions;
      slices: string[][];
      palette: FlexiblePalette;
      emissiveKeys?: string[];
    }
  | {
      kind: 'rgba-slices';
      dimensions: VoxelDimensions;
      rgba: Uint8Array;
    };

export interface VoxelModelSpec {
  id: string;
  name?: string;
  pivot?: { x: number; y: number; z: number };
  source?: VoxelSource;
  frames?: Record<string, VoxelSource>;
  defaultFrameId?: string;
  meta?: Record<string, unknown>;
}

export interface BakedVoxelStack {
  width: number;
  depth: number;
  height: number;
  slicesRgba: Uint8Array[];
  flatRgba?: Uint8Array;
  cacheKey: string;
}

export interface PaletteSlots {
  o: string;
  b: string;
  s: string;
  h: string;
  a: string;
  e: string;
}

export interface DualThemePalette {
  id: string;
  name: string;
  light: PaletteSlots;
  dark: PaletteSlots;
}

export interface Pose {
  dx: number;
  dy: number;
  tilt: number;
  scaleX: number;
  scaleY: number;
  stretchZ: number;
  yaw: number;
}

export interface Transform3D {
  x: number;
  y: number;
  z: number;
  yaw: number;
  tilt: number;
  /** Local X-axis forward/back tilt in radians (+pitch tips +Z toward +Y front). */
  pitch?: number;
  /** Local Y-axis side-to-side tilt in radians (+roll tips +Z toward +X right). */
  roll?: number;
  /** Progressive yaw twist in radians from bottom to top slices of a part (hips -> shoulders). */
  twistYaw?: number;
  /** Local IK target X/Y/Z offset deltas in voxels when the part uses RigLimbSpec. */
  tx?: number;
  ty?: number;
  tz?: number;
  scaleX: number;
  scaleY: number;
  stretchZ: number;
  opacity: number;
}

export const REST_TRANSFORM_3D: Transform3D = {
  x: 0,
  y: 0,
  z: 0,
  yaw: 0.34,
  tilt: 0,
  pitch: 0,
  roll: 0,
  twistYaw: 0,
  tx: 0,
  ty: 0,
  tz: 0,
  scaleX: 1,
  scaleY: 1,
  stretchZ: 1,
  opacity: 1,
};

export interface PartKeyframe extends Partial<Transform3D> {
  t: number;
  ease?: EasingSpec;
  frameId?: string;
  explode?: number;
}

export interface Keyframe {
  t: number;
  ease?: EasingSpec;
  dx?: number;
  dy?: number;
  y?: number;
  z?: number;
  tilt?: number;
  scaleX?: number;
  scaleY?: number;
  stretchZ?: number;
  yaw?: number;
  opacity?: number;
  frameId?: string;
  explode?: number;
}

export type ClipEffectSpec =
  | { type: 'orbits'; count: number; radiusRatio?: number; speed?: number; color?: SemanticTone }
  | { type: 'radar_arcs'; waves?: number; speed?: number; color?: SemanticTone }
  | { type: 'progress_arc'; speed?: number; arcRadians?: number; color?: SemanticTone }
  | { type: 'pulse_ring'; speed?: number; color?: SemanticTone }
  | { type: 'shockwave'; durationMs?: number; color?: SemanticTone }
  | { type: 'code_sparks'; count?: number; color?: SemanticTone }
  | { type: 'confetti'; count?: number }
  | { type: 'laser_beam'; fromT?: number; toT?: number; color?: SemanticTone }
  | { type: 'glitch_bars'; intensity?: number }
  | { type: 'zzz_float' }
  | { type: 'badge'; kind: 'dots' | 'alert' | 'check' | 'error' };

export interface CustomEffectSpec {
  type: string;
  fromT?: number;
  toT?: number;
  params?: Record<string, unknown>;
}

export type AnyEffectSpec = ClipEffectSpec | CustomEffectSpec;

export interface ClipEventSpec {
  t: number;
  name: string;
  payload?: unknown;
}

export type ClipPlayMode = 'loop' | 'once' | 'pingpong' | 'hold';

export interface MotionClip {
  id: string;
  name: string;
  mode: ClipPlayMode;
  durationMs: number;
  timeUnit?: 'normalized' | 'ms';
  blendInMs: number;
  blendOutMs: number;
  expression?: ExpressionKind;
  prop?: PropKind;
  semanticColor?: SemanticTone;
  spinYawTurns?: number;
  keyframes: Keyframe[];
  partTracks?: Record<string, PartKeyframe[]>;
  effects?: AnyEffectSpec[];
  events?: ClipEventSpec[];
  reduceMotionPose?: Partial<Pose>;
  meta?: Record<string, unknown>;
}

export type OpenMotionClip = MotionClip;

export interface RigLimbSpec {
  upperLength: number;
  lowerLength?: number;
  restTarget: { x: number; y: number; z: number };
  bendHint?: { x: number; y: number; z: number };
  samplesPerSegment?: number;
  flatSlices?: boolean;
}

export interface RigPartSpec {
  id: string;
  parentId?: string;
  model: VoxelModelSpec;
  offset: { x: number; y: number; z: number };
  zBias?: number;
  limb?: RigLimbSpec;
}

export interface ActorRigSpec {
  id: string;
  name?: string;
  rootModel?: VoxelModelSpec;
  parts?: RigPartSpec[];
  clips?: Record<string, MotionClip>;
  stateMap?: Record<string, string>;
  supportsExpression?: boolean;
  meta?: Record<string, unknown>;
}

export interface ViewCamera {
  yaw?: number;
  pitchScale?: number;
  sliceSpacing?: number;
  zoom?: number;
  roll?: number;
}

export interface RenderStyleOptions {
  outline?: false | { color: string; width: number };
  shadow?: false | { color: string; opacity?: number };
  depthShading?: false | { min: number; max: number };
  subSliceSteps?: number;
  artTickHz?: number;
  showSkeleton?: boolean;
}

export type ValidationProfile = 'avatar-strict' | 'freeform';

export interface EvaluatedPartFrame {
  partId: string;
  model: VoxelModelSpec;
  frameId?: string;
  worldTransform: Transform3D;
  explode: number;
  zBias: number;
  limbJoints?: {
    root: [number, number, number];
    mid?: [number, number, number];
    end: [number, number, number];
    samplesPerSegment?: number;
    flatSlices: boolean;
  };
}

export interface CharacterSpec {
  id: string;
  name: string;
  packId: string;
  supportsExpression: boolean;
  defaultPalette: string;
  views: VoxelViews;
  stateOverrides?: Record<string, string>;
  customClips?: Record<string, MotionClip>;
  signatureCommands?: string[];
}

export interface StylePack {
  id: string;
  name: string;
  version: string;
  characters: Record<string, CharacterSpec>;
}

export interface EvaluatedFrame {
  pose: Pose;
  shadowScale: number;
  shadowOpacity: number;
  expression: ExpressionKind;
  prop: PropKind;
  semanticColor: SemanticTone;
  effects: AnyEffectSpec[];
  clipId: string;
  clipProgress: number;
  elapsedMs: number;
  needsContinuousFrame: boolean;
  isBlending: boolean;
  isCommandActive: boolean;
  frameId?: string;
  explode?: number;
  opacity?: number;
  parts?: EvaluatedPartFrame[];
  triggeredEvents?: ClipEventSpec[];
}

export interface VoxletUri {
  scheme: 'voxlet' | 'pixel';
  packId: string;
  charId: string;
  paletteId?: string;
}

export interface GeometryReport {
  valid: boolean;
  meanIoU: number;
  viewIoU: { front: number; back: number; side: number; top: number };
  strayVoxelCount: number;
  totalVoxels: number;
  grounded: boolean;
  occupancyRatio: number;
  faceSupportOk: boolean;
  errors: string[];
  warnings: string[];
}

export interface ClipContinuityReport {
  clipId: string;
  valid: boolean;
  seamDelta: {
    dx: number;
    dy: number;
    tilt: number;
    scaleX: number;
    scaleY: number;
    stretchZ: number;
    yaw: number;
  };
  errors: string[];
  warnings: string[];
}

export interface TransitionReport {
  valid: boolean;
  maxDeltaPerFrame: { dy: number; dx: number; tilt: number; scaleY: number; yaw: number };
  errors: string[];
}

export const REST_POSE: Pose = {
  dx: 0,
  dy: 0,
  tilt: 0,
  scaleX: 1,
  scaleY: 1,
  stretchZ: 1,
  yaw: 0.34,
};

export interface VoxletAssetMeta {
  id: string;
  name: string;
  version?: string;
  author?: string;
  license?: string;
  tags?: string[];
  description?: string;
  preview?: string;
}

export interface VoxletBundle {
  schemaVersion: 1;
  kind: 'voxlet-asset';
  meta: VoxletAssetMeta;
  rig: ActorRigSpec;
  clips?: Record<string, MotionClip>;
  defaultClipId?: string;
}

export interface VoxletMotionBundle {
  schemaVersion: 1;
  kind: 'voxlet-motion';
  meta: VoxletAssetMeta;
  clip: MotionClip;
  expectedParts?: string[];
}

export interface VoxletRegistryEntry {
  id: string;
  name: string;
  kind: 'asset' | 'motion';
  path: string;
  tags?: string[];
  author?: string;
  preview?: string;
  dimensions?: VoxelDimensions;
}

export interface VoxletRegistryManifest {
  schemaVersion: 1;
  updatedAt?: string;
  assets: VoxletRegistryEntry[];
  motions: VoxletRegistryEntry[];
}
