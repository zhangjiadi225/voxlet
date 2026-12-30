// Rebuild covers from the same cast, camera and named clip used by Studio.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const bin = resolve(process.env.VOXLET_BIN ?? join(here, '../target/debug/voxlet'));
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const run = (...args) => execFileSync(bin, args, { stdio: ['ignore', 'ignore', 'inherit'] });
const times = {
  cinematic: 1600, anime: 840, 'hibit-3d': 15570, isometric: 3630, particle: 3790,
  retro: 320, classic: 800, cozy: 960, illustration: 1400, voxel: 600,
};
export const styleIds = Object.keys(times);

// Callers own the destination. Keep all intermediate scenes out of source folders.
export function renderPreview(id, output) {
  const duet = id === 'airmail';
  if (!duet && !Object.hasOwn(times, id)) throw Error('Unknown study ' + id);
  const src = duet ? join(here, 'authoring/airmail') : join(here, 'styles', id);
  const tmp = join(here, '../target');
  mkdirSync(tmp, { recursive: true });
  const root = mkdtempSync(join(tmp, id + '-'));
  try {
    const cast = read(join(src, duet ? 'duet.json' : 'cast.json'));
    const directories = new Set(Object.values(cast.assets).map(asset => asset.directory));
    for (const directory of directories) {
      if (!/^[\w-]+$/.test(directory)) throw Error('Invalid study directory ' + directory);
      const input = directory === 'base' ? src : join(src, directory);
      run('entity', 'build', join(input, 'entity.json'), '--out', join(root, directory));
    }
    run('entity', 'edit', root, '--request', JSON.stringify({ mode: 'compose', output: 'scene', cast }));
    const file = join(root, 'scene/scene.vxc');
    run('check', file);
    // Render the pixel grid at an integer scale, with extra detail for larger sources.
    const { canvas } = read(join(src, 'entity.json')).representations[cast.assets.base.rep];
    const scale = canvas ? Math.max(2, Math.round(480 / canvas[0])) : 1;
    const [width, height] = duet ? [512, 512] : (canvas ?? [768, 432]).map(n => n * scale);
    run('render-qa', file, '--out', join(root, 'qa'), '--width', String(width), '--height', String(height),
      '--upscale', '1', '--transparent', '--gif-frames', '0', '--preset', cast.cameras[0].id,
      '--clip', Object.values(cast.actors)[0].action, '--seek-ms', String(times[id] ?? 0));
    mkdirSync(dirname(output), { recursive: true });
    copyFileSync(join(root, 'qa/scroll-day.png'), output);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}
