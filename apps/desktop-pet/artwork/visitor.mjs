// Rebuild the two lightweight Voxlet pixel poses used while the 3D player
// starts or when it can't run. Requires the optional local artwork archive.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { camera, overscan } from '../src/art/visitor/pace.ts';
import { original } from './originals.mjs';

if (!process.argv[2]) throw new Error('Expected <scratch-directory>');
const work = resolve(process.argv[2]);
const visitor = resolve(import.meta.dirname, '../src/art/visitor');
const portrait = original('src/art/visitor/lamplighter.png');
const calibration = join(work, 'camera.json');
mkdirSync(work, { recursive: true });
writeFileSync(calibration, JSON.stringify({
  frozen_camera: {
    projection: 'orthographic',
    target: camera.target,
    yaw_deg: camera.yaw_rad * 180 / Math.PI,
    pitch_deg: camera.pitch_rad * 180 / Math.PI,
    ortho_height: camera.ortho_height_voxels / overscan,
    size: [560, 560],
    parallax: 0,
  },
  frozen_render: {
    shading: 'raw', detail: 'full', outline: false, lod_bias: 1,
    particle_budget: 1500000, secondary_motion: false, auto_tour: false,
  },
  views: [{ view_id: 'arrival', time_ms: 0, role: 'fit' }],
}));
execFileSync('voxlet', [
  'render-qa', join(visitor, 'starbridge.vxc'), '--out', work, '--gif-frames', '0',
  '--calibration-compare', calibration, '--width', '560', '--height', '560',
  '--clip', 'idle', '--upscale', '1', '--transparent', '--seek-ms', '0', '--shading', 'raw',
]);

// Quantize both silhouettes together to one editable PixelGridRecipe palette.
const size = 256;
const video = ['-pix_fmt', 'rgba', '-f', 'rawvideo'];
// Calibration renders include a solid matte even with --transparent.
// Clear only the exact color sampled from the empty corner before filtering.
const still = execFileSync('ffmpeg', [
  '-loglevel', 'error', '-nostdin', '-i', join(work, 'cal-arrival.png'), ...video, 'pipe:1',
], { maxBuffer: 4 * 560 * 560 });
const matte = still.readUint32BE(0);
for (let i = 0; i < still.length; i += 4) {
  if (still.readUint32BE(i) === matte) still[i + 3] = 0;
}
function scale(args, input) {
  return execFileSync('ffmpeg', [
    '-loglevel', 'error', ...args, '-vf', `scale=${size}:${size}:flags=lanczos`,
    '-frames:v', '1', ...video, 'pipe:1',
  ], { input });
}
const input = Buffer.concat([
  scale([...video, '-s', '560x560', '-i', 'pipe:0'], still),
  scale(['-i', portrait]),
]);
const pixels = execFileSync('ffmpeg', [
  '-loglevel', 'error', ...video, '-s', `${size}x${size}`, '-i', 'pipe:0', '-filter_complex',
  'split[a][b];[a]palettegen=max_colors=255[p];[b][p]paletteuse=dither=bayer:bayer_scale=4',
  ...video, 'pipe:1',
], { input });
const colors = new Map();
const symbols = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';
function token(n) {
  const i = n * 4;
  if (pixels[i + 3] === 0) return '.';
  const rgb = '#' + pixels.toString('hex', i, i + 3);
  if (!colors.has(rgb)) colors.set(rgb, symbols[colors.size] ?? String.fromCharCode(0x100 + colors.size));
  return colors.get(rgb);
}
const clips = ['arrival', 'seated'].map((id, i) => ({ id, start_frame: i, end_frame_incl: i, fps: 1 }));
const frames = clips.map((_, i) => Array.from({ length: size }, (_, y) =>
  Array.from({ length: size }, (_, x) => token((i * size + y) * size + x)).join('')
));
const palette = Object.fromEntries(Array.from(colors, ([color, key]) => [key, color]));
const recipe = { id: 'starbridge_poses', padding: 0, palette, frames, clips };
writeFileSync(join(visitor, 'poses.pixel.json'), JSON.stringify(recipe, null, 2) + '\n');
