// Art direction from orbit.py and movement.py (c) 2026 zhangjiadi225, MIT.
// These pure samples are also used by the native comparison tool.
import type {
  VoxletCamera, VoxletColorGrade, VoxletLightEmitter, VoxletLightField, VoxletLightFlare, VoxletLightSample,
} from '@voxlet/web';
import tracks from '../../../../../art/featured/eclipse-tracks.json' with { type: 'json' };
import { framing } from '../../../../playback/framing.ts';
import { ease, pulse, ramp, turn } from '../light.ts';
import { chamber, ECLIPSE_SECONDS, wingExposure } from './timing.ts';

type Sample = ReturnType<typeof chamber>;
type Color = [number, number, number];

const honey: Color = [1, .415, .076], ice: Color = [.063, .41, 1];
const tint = ([r, g, b]: Color, a: number): Color => [r * a, g * a, b * a];
const filaments: VoxletLightField['tracks'] = tracks.map(([u, v, intensity, angle, dx, dy, speed]) =>
  [u, v, intensity, angle, dx, dy, speed]);

export function eclipseField(camera: VoxletCamera, points: readonly { world: VoxletCamera['target'] }[]): VoxletLightField {
  const view = framing({ ...camera, yaw_rad: 0 });
  return {
    tracks: filaments,
    anchors: points.map(({ world }) => {
      const [x, y] = view.project(world);
      return [x, y];
    }),
    referenceHeight: 1080, response: .663,
    diffusion: [[0, .86], [1.44, .42 * 1.23], [2.36, .32 * 1.23], [3.36, .38 * 1.23],
      [4.9, .41 * 1.23], [6.5, .55 * 1.23]],
  };
}

function emitters({ t, edge, power, radius }: Sample, seeded: boolean) {
  const layers: VoxletLightEmitter[] = [{
    kind: 'stars', count: 5760, colors: [[.19, .53, 1], [1, .56, .26]],
    gain: (.6 + .86 * pulse(t, 5.92, .35)) * (1 - .83 * edge * (1 - ease(t, 5.56, 5.95))),
    controls: [t * turn / ECLIPSE_SECONDS, ease(t, 1.55, 3.71) * (1 - edge),
      .16 * ease(t, 5.63, 6.47) * (1 - ease(t, 6.47, 8.73)), .33 * pulse(t, 2.69, 1.15)],
  }];
  if (seeded && ((t > 1 && t < 3.38) || (t > 5.6 && t < 7.25))) {
    const release = t < 4;
    layers.push({
      kind: release ? 'release' : 'gather', count: 24, samples: 64, seed: 5703,
      controls: [t - (release ? 1.045 : 5.605), .22, 0, 0],
      colors: [[.26, .095, 1], [.12, .56, 1], [1, .64, .21], [1, .28, .05], ice, [1, .9, .82]],
    });
  }
  if (power > .0001) {
    const spread = ease(t, 2.1, 3.27);
    layers.push({
      kind: 'filaments', count: 525, gain: power,
      controls: [t - 3.12, 1 - spread, .9 + .1 * ease(t, 2.34, 3.65), 0],
      colors: [honey, [1, .183, .036], ice, [.13, .84, 1], [1, .72, .31], [1, .87, .62]],
    }, {
      kind: 'dust', count: 21500, gain: power, colors: [honey, [.039, .33, 1]],
      controls: [t - 3.4, .34 + .66 * spread, 0, 0],
    });
    if (radius > .001) layers.push({
      kind: 'rim', count: 51000, gain: power,
      colors: [[1, .275, .033], [.034, .38, 1], [1, .71, .22], [1, .85, .62]],
    });
  }
  const age = Math.max(t - 5.652, 0);
  const ignition = ease(t, 5.648, 5.746);
  if (t > 5.652 && t < 6.7) {
    const gain = ignition * (1 - ease(t, 5.96, 6.697));
    const controls = [age, 1 - Math.exp(-3.26 * age), 0, 0] as const;
    layers.push({
      kind: 'shell', count: 46750, controls, gain, colors: [[.24, .67, 1], [1, .54, .12]],
    }, {
      kind: 'streaks', count: 1450, samples: 60, seed: 2847, controls, gain,
      colors: [[.048, .25, 1], [1, .72, .31]],
    });
  }
  if (t > 5.648 && t < 7.77) layers.push({
    kind: 'fan', count: 46750, gain: ignition * (1 - ease(t, 6.29, 7.77)), colors: [[.041, .38, 1], honey],
    controls: [age, 1 - (1 - ramp(t, 5.64, 6.92)) ** 3, 0, 0],
  });
  return layers;
}

function flares({ t, angle, power, cut, radius }: Sample) {
  const result: VoxletLightFlare[] = [];
  const thin = pulse(t, 5.293, .11), birth = pulse(t, 5.753, .091), echo = pulse(t, 6.515, .267);
  const amp = 1.39 * pulse(t, 1.21, .096) + 2.5 * thin + 9 * birth + 1.8 * echo;
  if (amp >= .002) {
    const cool = Math.min(1, birth * 1.94 + echo * .87);
    const span = .21 + .57 * thin + .66 * birth + .12 * echo;
    const q = -.04 * echo, b = q + .7854;
    result.push({
      center: [0, 0], color: tint([1 - .72 * cool, .64 - .04 * cool, .25 + .75 * cool], amp),
      rays: [[q, span, 1, 1], [q + turn / 4, span * .5, .8, .68],
        [b, span * .33, .66, .18], [b + turn / 4, span * .33, .66, .18],
        [0, .28 + .71 * birth + .31 * echo, 3.5, .33], [turn / 4, .16 + .37 * birth, 11, .11]],
      glow: [[.045, .097], [.18, .014]],
    });
  }
  if (power > .001 && radius > .001) {
    const a = 2.1 + t * 1.32 + angle;
    const q = -angle - .12;
    for (const i of [0, 1]) {
      const r = (i === 0 ? 1 : -1) * 1.022 * radius;
      const strength = power * (1 - cut) * (.79 + .58 * Math.sin(5 * t + i * 2));
      result.push({
        center: [r * Math.cos(a), r * Math.sin(a)], color: tint(i === 0 ? honey : [.085, .42, 1], strength),
        rays: [[q, .178, .82, 2.8], [-angle, .33, 2, 1.2],
          [q + turn / 4, .089, .72, 1.8], [q + .7854, .059, .75, .45]],
        glow: [[.017, .62], [.057, .14]],
      });
    }
  }
  return result;
}

export function eclipseFrame(t: number, camera: VoxletCamera, seeded: boolean, mode: 'show' | 'interactive' = 'show') {
  const s = chamber(t);
  const disc = ease(t, 1.12, 2.88) * (1 - ease(t, 5.75, 7.55));
  const zoom = .96 - .34 * disc;
  const yaw = .19 * (1 - ease(t, .3, 1.8)) - .21 * pulse(t, 7.28, .56);
  const view = { ...camera, yaw_rad: yaw, ortho_height_voxels: camera.ortho_height_voxels / zoom };
  const grade: VoxletColorGrade = {
    brightness: wingExposure(t), saturation: 1.3, sepia: .38 * pulse(t, 6.51, .34),
  };
  // The wider show uses the full height. The interactive viewport softens
  // all four edges, including while the user holds a sample.
  if (mode === 'interactive') grade.feather = [.07, .06, .07, .06];
  else grade.frameFeather = [.08, 0, .08, 0];
  const sample: VoxletLightSample = {
    time: t, center: [s.x, s.y], angle: s.angle, tilt: s.tilt, radius: s.radius,
    stretch: s.edge, flatten: s.cut, collapse: s.seal,
    emitters: emitters(s, seeded), flares: flares(s),
    atmosphere: {
      power: s.power, intensity: .76 * (1 - ease(t, 4.84, 5.46) * (1 - ease(t, 5.54, 5.84))),
      gradient: [[.0025, .015, .047], [.057, .009, .004]],
      horizon: [.001, .005, .019], cloud: [.014, .002, .012],
      penumbra: [[.006, .1, .26], [.23, .041, .002]],
      accents: [tint([.007, .045, .105], pulse(t, 5.89, .28)), tint([.023, .014, .053], pulse(t, 2.22, .55)),
        tint([.105, .048, .013], pulse(t, 6.33, .38))],
    },
  };
  return { camera: { ...view, target: framing(view).point(-s.x, -s.y, 0) }, grade, sample };
}
