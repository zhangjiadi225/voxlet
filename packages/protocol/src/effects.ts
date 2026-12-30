import type { VoxletPoint3, VoxletParticleMotion } from './index.js';
import type { VoxletColorGrade, VoxletLightField, VoxletLightSample } from './post.js';

export * from './post.js';

/** A point on the current evaluated rig, or a fixed location in world coordinates.
 * Actor offsets start at the selected point and use the actor's scaled local axes. */
export type VoxletEffectAnchor =
  | { world: VoxletPoint3; actor?: never; bone?: never; socket?: never; offset?: never }
  | { actor: string; world?: never; bone?: string; socket?: never; offset?: VoxletPoint3 }
  | { actor: string; world?: never; socket: string; bone?: never; offset?: VoxletPoint3 };

/** Positions and forces are world units. The source and optional target
 * surfaces live in the current local frame of their own attachment. */
export interface VoxletParticleField {
  kind: 'field';
  count: number;
  size: number;
  seed?: number;
  source?: { kind: 'point' } | { kind: 'line'; end: VoxletPoint3 }
    | { kind: 'plane'; u: VoxletPoint3; v: VoxletPoint3 } | { kind: 'model'; asset: string };
  to?: VoxletEffectAnchor;
  targetModel?: string;
  velocity?: VoxletPoint3;
  acceleration?: VoxletPoint3;
  wind?: VoxletPoint3;
  curve?: VoxletPoint3;
  attraction?: number;
  vortex?: number;
  turbulence?: number;
  spread?: number;
  glow?: number;
  material?: 'disc' | 'pixel' | 'mist';
  endSize?: number;
  endColor?: number;
  endAlpha?: number;
  release?: number;
  stagger?: number;
  flow?: boolean;
  cycles?: number;
  ease?: 'linear' | 'smooth' | 'in' | 'out';
}

export type VoxletEffectKind =
  | VoxletParticleField
  | { kind: 'preset'; motion: VoxletParticleMotion; from?: number; to?: number;
      cycles?: number; ease?: 'linear' | 'smooth' | 'in' | 'out'; glow?: number }
  | {
      kind: 'shadow';
      /** Full footprint width and length in world units. Length defaults to width. */
      width: number;
      length?: number;
      /** Vertical caster extent above the anchor. Defaults to a contact ellipse. */
      height?: number;
      /** Direction of the light rays, with negative Z. Defaults to overhead. */
      light?: VoxletPoint3;
      /** Horizontal receiving plane. Defaults to the scene's base ground. */
      groundZ?: number;
      /** Edge attenuation exponent. Zero gives a hard silhouette. */
      falloff?: number;
    }
  | { kind: 'glow'; radius: number }
  | { kind: 'beam'; to: VoxletEffectAnchor; width: number; glow?: number }
  | { kind: 'trail'; width: number; historyMs: number; breakDistance?: number }
  | { kind: 'burst'; count: number; radius: number; width: number; seed?: number }
  | { kind: 'shockwave'; radius: number; width: number };

/** Screen effects use virtual pixels before upscaling. Ground shadows use world units. */
export interface VoxletEffectTrack {
  delayMs?: number;
  durationMs: number;
  at: VoxletEffectAnchor;
  /** Packed 0xRRGGBB colour. */
  color: number;
  alpha?: number;
  /** Omit to follow anchor depth. Zero places the track above the scene geometry. */
  depth?: number;
  fadeInMs?: number;
  fadeOutMs?: number;
  effect: VoxletEffectKind;
}

export type VoxletEffectCommand =
  | { op: 'grade'; grade: VoxletColorGrade | null }
  | { op: 'lightField'; field: VoxletLightField | null }
  | { op: 'lightSample'; sample: VoxletLightSample }
  | { op: 'play'; id: string; startMs: number; tracks: readonly VoxletEffectTrack[] }
  | { op: 'cancel'; id: string }
  | { op: 'clock'; timeMs: number | null }
  | { op: 'clear' };

export type VoxletEffectRequest = { op: 'effect'; command: VoxletEffectCommand };
export type VoxletEffectResult = { ok: true } | { ok: false; reason: string };
