import type { VoxletEffectTrack, VoxletParticleField } from '@voxlet/protocol';

export type VoxletWeather = 'rain' | 'snow' | 'smoke' | 'fire' | 'splash' | 'ash';

type FieldControls = Omit<VoxletParticleField, 'kind'>;
type Recipe = {
  periodMs: number;
  color: number;
  alpha: number;
  field: FieldControls;
};

// Build fresh vectors for each track. Editing an emitter after construction
// must not change another clip or the defaults of a future play command.
const recipes: Record<VoxletWeather, () => Recipe> = {
  rain: () => ({
    periodMs: 800, color: 0xb3dcff, alpha: 0.73,
    field: {
      count: 640, size: 1.6, material: 'pixel', seed: 181,
      source: { kind: 'plane', u: [40, 0, 0], v: [0, 18, 0] },
      velocity: [0, 0, -30], acceleration: [0, 0, -8], wind: [1.2, 0.2, 0],
      spread: 1.1, endAlpha: 0.32,
    },
  }),
  snow: () => ({
    periodMs: 4000, color: 0xf4fbff, alpha: 0.9,
    field: {
      count: 320, size: 2.8, material: 'disc', seed: 293,
      source: { kind: 'plane', u: [40, 0, 0], v: [0, 18, 0] },
      velocity: [0, 0, -5], wind: [0.6, 0, 0], turbulence: 0.28, spread: 0.65,
      endSize: 1.8, endAlpha: 0.2,
    },
  }),
  smoke: () => ({
    periodMs: 2000, color: 0x87909d, alpha: 0.36,
    field: {
      count: 72, size: 7, material: 'mist', seed: 367,
      velocity: [0, 0, 3.2], wind: [0.8, 0, 0], turbulence: 0.45, spread: 0.8,
      endSize: 26, endColor: 0xd0d6da, endAlpha: 0,
    },
  }),
  fire: () => ({
    periodMs: 800, color: 0xffe58a, alpha: 0.95,
    field: {
      count: 96, size: 5, material: 'mist', seed: 439,
      velocity: [0, 0, 3.5], acceleration: [0, 0, 2], turbulence: 0.45, spread: 1.2,
      glow: 0.55, endSize: 1, endColor: 0xf3400c, endAlpha: 0,
    },
  }),
  splash: () => ({
    periodMs: 650, color: 0xbbeaff, alpha: 0.9,
    field: {
      count: 84, size: 2.6, material: 'disc', seed: 577,
      velocity: [0, 0, 7], acceleration: [0, 0, -24], spread: 5.2,
      endSize: 1, endAlpha: 0,
    },
  }),
  ash: () => ({
    periodMs: 4000, color: 0xffb877, alpha: 0.84,
    field: {
      count: 128, size: 1.8, material: 'pixel', seed: 641,
      source: { kind: 'plane', u: [16, 0, 0], v: [0, 6, 0] },
      velocity: [0, 0, 2.2], wind: [1.1, 0.2, 0], turbulence: 0.36, spread: 0.9,
      endColor: 0x716d67, endSize: 1, endAlpha: 0,
    },
  }),
};

export type VoxletWeatherOptions = Pick<VoxletEffectTrack, 'at'>
  & Partial<Omit<VoxletEffectTrack, 'at' | 'effect'>>
  & { field?: Partial<FieldControls> };

/** Create a native field track. Rain and snow start at the corner of a 40 × 18
 * plane, ash uses 16 × 6. Replace field.source to emit from a model surface.
 * Speed is in world units per second and size is in virtual pixels.
 *
 * @example
 * sendEffectCommand(engine, {
 *   op: 'play', id: 'storm', startMs: 0,
 *   tracks: [
 *     weatherTrack('rain', { at: { world: [-20, -9, 26] }, field: { seed: 42 } }),
 *     weatherTrack('splash', { at: { actor: 'runner', bone: 'foot' }, delayMs: 450 }),
 *   ],
 * });
 */
export function weatherTrack(
  kind: VoxletWeather,
  { field, ...track }: VoxletWeatherOptions,
): VoxletEffectTrack & { effect: VoxletParticleField } {
  const recipe = recipes[kind]();
  const flow = kind !== 'splash';
  const durationMs = track.durationMs ?? (flow ? 8000 : recipe.periodMs);
  const cycles = flow ? Math.max(1, Math.round(durationMs / recipe.periodMs)) : 1;
  return {
    color: recipe.color, alpha: recipe.alpha, ...track, durationMs,
    effect: { ...recipe.field, flow, cycles, ...field, kind: 'field' },
  };
}
