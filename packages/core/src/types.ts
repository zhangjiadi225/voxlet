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

export interface Keyframe {
  t: number;
  ease?: EasingName;
  dx?: number;
  dy?: number;
  tilt?: number;
  scaleX?: number;
  scaleY?: number;
  stretchZ?: number;
  yaw?: number;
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

export type ClipPlayMode = 'loop' | 'once' | 'pingpong';

export interface MotionClip {
  id: string;
  name: string;
  mode: ClipPlayMode;
  durationMs: number;
  blendInMs: number;
  blendOutMs: number;
  expression?: ExpressionKind;
  prop?: PropKind;
  semanticColor?: SemanticTone;
  spinYawTurns?: number;
  keyframes: Keyframe[];
  effects?: ClipEffectSpec[];
  reduceMotionPose?: Partial<Pose>;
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
  effects: ClipEffectSpec[];
  clipId: string;
  clipProgress: number;
  elapsedMs: number;
  needsContinuousFrame: boolean;
  isBlending: boolean;
  isCommandActive: boolean;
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
