import type { VoxletEffects } from '@voxlet/web';
import { ease, glow, gold, pulse, ring, seed, turn, white } from './light.ts';

// Centres measured on the screen-projected night plate. Leave the model
// clear while little arcs of wet paint catch the light around each star.
export function starfield(fx: VoxletEffects, t: number) {
  const opacity = ease(t, 4.25, 4.82) * (1 - ease(t, 7.85, 8.68));
  if (opacity <= 0) return;
  const stars = [[-.63, -.43, .12], [-.456, -.475, .06], [.062, -.452, .069],
    [.397, -.402, .112], [.79, -.423, .102]];
  for (const [j, [x,y,r]] of stars.entries()) {
    const glint = pulse(t, 4.88 + .65 * j, .42);
    glow(fx, x, y, r * 1.4, gold, opacity * (.14 + .46 * glint));
    for (let i = 1; i <= 71; i++) {
      const angle = seed(i * 3) * turn + (t - 4.2) * (.65 + .39 * seed(i)) * (j % 2 ? -1 : 1);
      const d = r * (.25 + 1.28 * seed(i * 7));
      const color = d < .76 * r ? (i % 4 ? gold : white) : i % 5 ? 0x4972b3 : 0xffde92;
      ring(fx, x, y, d, d * .89, .0013 + .004 * seed(i + 42), color, opacity * (.17 + .39 * glint) * seed(i + 21), -.41, angle, .05 + .25 * seed(i + 247));
    }
  }
}
