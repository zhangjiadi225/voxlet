type Feather = readonly [left: number, top: number, right: number, bottom: number];

/** Display-space controls. Sepia and feather distances are fractions in [0, 1]. */
export interface VoxletColorGrade {
  contrast?: number;
  saturation?: number;
  brightness?: number;
  sepia?: number;
  /** Fade the subject to transparent over these fractions of its width and height. */
  feather?: Feather;
  /** An optional second mask for the combined frame, including its shadows. */
  frameFeather?: Feather;
  /** Visible rectangle in fractions of the output, measured from the top left. */
  crop?: readonly [x: number, y: number, width: number, height: number];
  /** Up to three successive zero-offset shadows. Sigma is in output pixels. */
  shadows?: readonly (readonly [sigmaPx: number, rgb: number, alpha: number])[];
}

type RGB = readonly [number, number, number];
type Pair = readonly [number, number];

/** Static data shared by every sample, uploaded only when the field changes. */
export interface VoxletLightField {
  /** Orbit, spread, intensity, initial angle, radial bias, height bias and speed. */
  tracks?: readonly (readonly [number, number, number, number, number, number, number])[];
  /** Projected source in image heights about the centre, positive Y up. */
  anchors?: readonly Pair[];
  /** Up to six [mip level, linear weight] pairs. Defaults to direct light. */
  diffusion?: readonly Pair[];
  /** Reference height in pixels for point radiance and flare widths. */
  referenceHeight?: number;
  /** Exponent applied to 1 - exp(-flux). */
  response?: number;
}

/** Each layer uses independent linear RGB stops, controls and deterministic seed. */
export type VoxletLightEmitter = {
  count: number;
  seed?: number;
  gain?: number;
} & (
  | { kind: 'stars'; colors: readonly [RGB, RGB]; controls: readonly [phase: number, drag: number, displacement: number, spin: number] }
  | { kind: 'filaments'; colors: readonly [RGB, RGB, RGB, RGB, RGB, RGB]; controls: readonly [age: number, spread: number, expansion: number, unused: 0] }
  | { kind: 'dust'; colors: readonly [RGB, RGB]; controls: readonly [age: number, expansion: number, unused: 0, unused2: 0] }
  | { kind: 'rim'; colors: readonly [RGB, RGB, RGB, RGB] }
  | { kind: 'shell' | 'fan'; colors: readonly [RGB, RGB]; controls: readonly [age: number, expansion: number, unused: 0, unused2: 0] }
  | { kind: 'streaks'; colors: readonly [RGB, RGB]; samples: number; controls: readonly [age: number, expansion: number, unused: 0, unused2: 0] }
  | { kind: 'release' | 'gather'; colors: readonly [RGB, RGB, RGB, RGB, RGB, RGB]; samples: number; controls: readonly [age: number, history: number, unused: 0, unused2: 0] }
);

export interface VoxletLightFlare {
  center: Pair;
  color: RGB;
  /** Up to six [rotation in radians, span in image heights, width in reference pixels, gain]. */
  rays: readonly (readonly [number, number, number, number])[];
  /** Two [radius, gain] pairs. */
  glow: readonly [Pair, Pair];
}

export interface VoxletAtmosphere {
  intensity: number;
  power: number;
  gradient: readonly [RGB, RGB];
  horizon: RGB;
  cloud: RGB;
  penumbra: readonly [RGB, RGB];
  /** Wide glow, inner glow and annular glow. */
  accents: readonly [RGB, RGB, RGB];
}

/** One complete, reversible analytical sample. No implicit clock or accumulated history. */
export interface VoxletLightSample {
  /** Seconds. Spatial values use image heights and angles use radians. */
  time: number;
  center?: Pair;
  radius?: number;
  angle?: number;
  tilt?: number;
  stretch?: number;
  flatten?: number;
  collapse?: number;
  /** Up to eight independent layers. Count is per track for filaments and per anchor for release/gather. */
  emitters: readonly VoxletLightEmitter[];
  atmosphere?: VoxletAtmosphere;
  /** Up to four independently oriented diffraction patterns. */
  flares?: readonly VoxletLightFlare[];
}
