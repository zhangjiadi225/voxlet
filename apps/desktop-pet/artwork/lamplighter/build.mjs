// Compile production cel sheets with a matching voxlet CLI and FFmpeg on PATH.
// The CLI owns card packing, rig compilation and .vxc encoding.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { original } from '../originals.mjs';
import { clips, duration } from './clips.ts';

const paths = process.argv.slice(2).map((p) => resolve(p));
if (paths.length === 2) paths.unshift(original('artwork/lamplighter/sheets'));
const [source, work, output] = paths;
if (!output) throw Error('Expected [sheet-directory] <working-directory> <output.vxc>');
mkdirSync(work, { recursive: true });
const run = (bin, args, input) => execFileSync(bin, args, { input, maxBuffer: 128 * 1024 * 1024 });
const codec = (args, input) => run('ffmpeg', ['-loglevel', 'error', '-nostdin', '-y', ...args], input);
const json = (path) => JSON.parse(readFileSync(join(work, path), 'utf8'));
const write = (path, value) => writeFileSync(join(work, path), JSON.stringify(value, null, 2));
const cell = 418,
  side = 464;
const atlas = Buffer.alloc(side * 7 * side * 9 * 4);

// Fixed anchors measured on the approved sheets. x is the body axis, not
// the centre of a silhouette whose tail, arms or carried object may swing.
// The third entry is the soles' height from the shared ground in flight.
const sheets = {
  day: [
    [215, 416],
    [219, 416],
    [222, 416],
    [228, 403],
    [227, 404],
    [228, 403],
    [219, 401],
    [218, 401],
    [218, 403],
  ],
  play: [
    [234, 403],
    [224, 403],
    [222, 403],
    [224, 402],
    [222, 402],
    [221, 402],
    [220, 379],
    [200, 352],
    [203, 345],
  ],
  hello: [
    [232, 399],
    [217, 399],
    [216, 399],
    [218, 382],
    [214, 382],
    [212, 382],
    [214, 408],
    [209, 401, 7],
    [207, 400, 8],
  ],
  study: [
    [214, 400],
    [212, 399],
    [211, 399],
    [214, 399],
    [212, 399],
    [211, 399],
    [214, 399],
    [212, 399],
    [211, 399],
  ],
  night: [
    [193, 403],
    [197, 403],
    [197, 403],
    [198, 402],
    [198, 401],
    [193, 401],
    [206, 398],
    [210, 398],
    [210, 392],
  ],
  leap: [
    [217, 399],
    [198, 395],
    [202, 395],
    [210, 398],
    [206, 390, 18],
    [213, 328, 83],
    [218, 405],
    [204, 403],
    [195, 406],
  ],
  step: [
    [223, 400],
    [219, 396],
    [207, 399],
    [213, 400],
    [217, 400],
    [223, 399],
    [216, 401],
    [213, 400],
    [218, 401],
  ],
};

for (const [column, [name, anchors]] of Object.entries(sheets).entries()) {
  const rgba = codec(['-i', join(source, name + '.png'), '-f', 'rawvideo', '-pix_fmt', 'rgba', 'pipe:1']);
  if (rgba.length !== cell * cell * 9 * 4) throw Error('Expected a 1254 px square sheet: ' + name);
  for (const [row, [cx, base, lift = 0]] of anchors.entries()) {
    const x0 = (row % 3) * cell,
      y0 = Math.floor(row / 3) * cell;
    const axis = column < 4 ? 220 : 232;
    const top = name === 'hello' && row >= 3 ? (row < 6 ? -9 : -16) : 0;
    const bottom = name === 'hello' && row < 6 ? (row < 3 ? 409 : 402) : cell;
    for (let y = top; y < bottom; y++)
      for (let x = 0; x < cell; x++) {
        const src = ((y0 + y) * cell * 3 + x + x0) * 4;
        // Discard only the near-transparent sheet matte and retain edge coverage.
        if (rgba[src + 3] < 32) continue;
        const dx = x - cx + axis,
          dy = y - base + 424 - lift;
        if (dx < 0 || dx >= side || dy < 0 || dy >= side) {
          if (rgba[src + 3] > 128)
            throw Error('Outside registered cell ' + name + (row + 1) + ' ' + dx + ',' + dy);
          continue;
        }
        const dest = ((dy + row * side) * side * 7 + column * side + dx) * 4;
        atlas.writeUInt32LE(rgba.readUInt32LE(src), dest);
      }
  }
}
const sheet = join(work, 'cells.png');
codec(
  [
    '-f',
    'rawvideo',
    '-pix_fmt',
    'rgba',
    '-s',
    side * 7 + 'x' + side * 9,
    '-i',
    'pipe:0',
    '-frames:v',
    '1',
    sheet,
  ],
  atlas
);
run('voxlet', [
  'dissect-sprite',
  sheet,
  '--hand-drawn',
  '--grid',
  '7x9',
  '--id',
  'lantern',
  '--out-pack',
  join(work, 'pack'),
  '--out-scene',
  join(work, 'scene'),
]);
const pack = json('pack/pack.json');
pack.meta.license = 'MIT';
pack.meta.author = 'Voxlet';
pack.meta.description = 'The lamplighter · original painted desktop actions';
pack.cards[0].frames = Array.from(
  { length: 63 },
  (_, i) => pack.cards[0].frames[(i % 9) * 7 + Math.floor(i / 9)]
);
pack.cards[0].file = pack.cards[0].frames[0];
write('pack/pack.json', pack);

const rigPath = 'pack/rigs/lantern_rig.rig.json';
const rig = json(rigPath);
const template = rig.clips[0].tracks[0];
const key = template.keyframes[0];
rig.clips = Object.entries(clips).map(([id, beats]) => {
  const loop = id === 'walk' || id === 'idle';
  let clock = 0;
  const keyframes = beats.map(({ frame, ms }) => {
    const t = clock / duration(id);
    clock += ms;
    return { ...key, frame_index: frame, t };
  });
  keyframes.push({ ...keyframes.at(loop ? 0 : -1), t: 1 });
  return {
    id,
    mode: loop ? 'Loop' : 'Once',
    duration_ms: clock,
    tracks: [{ ...template, keyframes }],
    art_tick_hz: 0,
  };
});
write(rigPath, rig);
const scene = json('scene/scene.json');
scene.actors[0].id = 'lamplighter';
scene.scroll_tour = [];
scene.environment.lights = [];
scene.environment.wind_strength = 0;
Object.assign(scene.camera_presets[0], { target: [0, 0, 12], pitch_rad: 0, ortho_height_voxels: 24 });
write('scene/scene.json', scene);
run('voxlet', ['build', join(work, 'scene/scene.json'), '--out', output]);
process.stdout.write(run('voxlet', ['check', output]));
