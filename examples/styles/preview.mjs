// Rebuild covers from the same cast, camera and named clip used by Studio.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const bin = resolve(process.env.VOXLET_BIN ?? join(here, '../../target/debug/voxlet'));
const tmp = join(here, '../../target/style-previews');
mkdirSync(tmp, { recursive: true });
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const run = (...args) => execFileSync(bin, args, { stdio: 'inherit' });
const times = {
  cinematic: 1600, anime: 840, 'hibit-3d': 15570, isometric: 3630, particle: 3790,
  retro: 320, classic: 800, cozy: 960, illustration: 1400, voxel: 600,
};
for (const id of process.argv.length > 2 ? process.argv.slice(2) : Object.keys(times)) {
  if (!Object.hasOwn(times, id)) throw Error('Unknown study ' + id);
  const src = join(here, id);
  const root = mkdtempSync(join(tmp, id + '-'));
  const cast = read(join(src, 'cast.json'));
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
  const [width, height] = (canvas ?? [768, 432]).map(n => n * scale);
  run('render-qa', file, '--out', join(root, 'qa'), '--width', String(width), '--height', String(height),
    '--upscale', '1', '--transparent', '--gif-frames', '0', '--preset', cast.cameras[0].id,
    '--clip', cast.actors.subject.action, '--seek-ms', String(times[id]));
  copyFileSync(join(root, 'qa/scroll-day.png'), join(src, 'preview.png'));
  console.log(id, root);
}
