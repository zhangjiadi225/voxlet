import { ease, pulse, turn } from '../light.ts';
import { PARTICLE_MOTIONS } from '../../../../registries/particleMotions.ts';

export const ECLIPSE_SECONDS = PARTICLE_MOTIONS.eclipse.ms / 1000;
const returnLead = 1.06;

// Match the native dissolve and assembly to the two cuts of the 9 s study.
// The clip and light field stay on the score clock, also when scrubbing.
export function actorPhase(progress: number) {
  const t = progress * ECLIPSE_SECONDS;
  const hold = .26 * ease(t, .84, 1.92) * (1 - ease(t, 1.95, 2.79));
  const lead = returnLead * ease(t, 5.55, 6.91);
  return Math.min(1, (t * ease(t, .6, .9) - hold + lead) / ECLIPSE_SECONDS);
}

// The native point sprites cover less of a pixel than the solid wing.
// Balance their luminous energy across both changes of renderer.
export function wingExposure(t: number, hasField: boolean) {
  const phase = actorPhase(t / ECLIPSE_SECONDS);
  const landed = ECLIPSE_SECONDS - returnLead;
  if (phase === 0) return 1.24;
  if (phase === 1) return .96 + .28 * ease(t, landed, landed + .35);
  const dim = ease(t, 1.56, 2.49) * (1 - ease(t, 6.34, 6.57));
  return 1.87 * (1 - dim) + (hasField ? .03 : .64) * dim;
}

// Time is the sampled score in seconds. All lengths are fractions of
// the image height, including the offset applied to the native camera.
export function chamber(t: number) {
  const edge = ease(t, 4.45, 5.3);
  const seal = ease(t, 5.12, 5.55);
  const cut = ease(t, 4.78, 5.31);
  const radius = ease(t, 1.45, 3.34) * (1 - edge) * (.168 + .03 * ease(t, 3.1, 4.86));
  const angle = (.36 * Math.cos((t - 2.68) * 1.31) + .06) * (1 - cut);
  const tilt = (.23 + .135 * Math.cos((t - 3.15) * 1.55)) * (1 - cut);
  const u = t * turn / ECLIPSE_SECONDS;
  const float = (1 - ease(t, 4.4, 5.14)) * ease(t, .8, 1.6);
  const x = float * (.027 * Math.sin(u - .12) + .043 * pulse(t, 2.43, .85) - .015 * pulse(t, 3.93, .56));
  const y = float * (.033 * Math.sin(2 * u + .37) - .041 * pulse(t, 2.15, .6) + .035 * pulse(t, 4.2, .71));
  const power = ease(t, 1.87, 3.26) * (1 - ease(t, 5.189, 5.55));
  return { t, x, y, radius, angle, tilt, edge, seal, cut, power };
}
