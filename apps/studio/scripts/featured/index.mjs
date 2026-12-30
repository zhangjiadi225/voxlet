// Studio-only art. Build each authored scene in its own project, run the same
// structural checks as the gallery and take the cover from its GPU output.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ffmpeg, plate } from './images.mjs';
import { morpho } from './morpho.mjs';
import { spirits } from '../../src/registries/featured/bestiary.ts';
import { qingqiu } from './models/qingqiu/index.mjs';
import { sanctuary } from './models/island.mjs';
import { backdrop, enamel } from './nocturne.mjs';
import { nightPort } from './models/night/index.mjs';

const studio = fileURLToPath(new URL('../..', import.meta.url));
const root = resolve(studio, '../..');
const cli = resolve(process.env.VOXLET_BIN || join(root, 'target/debug/voxlet'));
const dest = join(studio, 'public/playground');
const run = (...args) => execFileSync(cli, args, { stdio: ['ignore', 'ignore', 'inherit'] });
const study = (id, file) => JSON.parse(readFileSync(join(root, 'examples/styles', id, file + '.json')));
const entries = {
  'hibit-3d': () => ({ source: enamel(study('hibit-3d', 'entity')), cast: study('hibit-3d', 'cast'),
    extra: { setting: () => backdrop(study('hibit-3d', 'setting/entity')) }, ms: 15570 }),
  isometric: () => ({ ...nightPort(), ms: 420 }),
  qingqiu: () => qingqiu(),
  ...Object.fromEntries([...spirits.map(s => s.id).filter(id => id !== 'jiuwei'), 'lake']
    .map(id => ['qingqiu-' + id, () => qingqiu(id)])),
  shanhai: () => ({ ...sanctuary(), ms: 490 }),
  anime: () => ({ bundle: join(root, 'apps/desktop-pet/src/art/visitor/starbridge.vxc'), ms: 1200 }),
  particle: () => ({ source: morpho(study('particle', 'entity'), plate('morpho')), cast: study('particle', 'cast'), ms: 3120 }),
};
mkdirSync(dest, { recursive: true });
mkdirSync(join(root, 'target'), { recursive: true });
const work = mkdtempSync(join(root, 'target/studio-featured-'));
async function prepare(id) {
  const { source, cast, ms = 0, extra, bundle } = await entries[id]();
  const dir = join(work, id);
  mkdirSync(dir);
  // Read the shipped character without linking the desktop host into Studio.
  const file = bundle ?? join(dir, 'scene/scene.vxc');
  if (!bundle) {
    for (const { directory } of Object.values(cast.assets)) {
      const json = join(dir, directory + '.json');
      writeFileSync(json, JSON.stringify(directory === 'base' ? source : extra[directory]()));
      run('entity', 'build', json, '--out', join(dir, directory));
    }
    run('entity', 'edit', dir, '--request', JSON.stringify({ mode: 'compose', output: 'scene', cast }));
  }
  run('check', file);
  const qa = join(dir, 'qa');
  const compare=[];
  const raw=id.startsWith('qingqiu')||id==='isometric';
  if(raw||id==='shanhai') {
    const camera=cast.cameras[0];
    const config=join(dir,'cover.json');
    writeFileSync(config,JSON.stringify({
      frozen_camera:{projection:'orthographic',target:camera.target,yaw_deg:camera.yaw_rad*180/Math.PI,
        pitch_deg:camera.pitch_rad*180/Math.PI,ortho_height:camera.ortho_height_voxels,size:[960,540],parallax:0},
      frozen_render:{shading:raw?'raw':'anime',detail:'full',outline:false,lod_bias:1,particle_budget:1500000,
        secondary_motion:false,auto_tour:false},
      views:[{view_id:'full',time_ms:ms,role:'fit'}],
    }));
    compare.push('--calibration-compare',config);
    if(raw) compare.push('--shading','raw');
  }
  run('render-qa', file, '--out', qa, '--width', '960', '--height', '540', '--upscale', '1', '--transparent',
    '--gif-frames', '0', ...(cast ? ['--preset', cast.cameras[0].id] : []), '--clip', 'idle', '--seek-ms', String(ms), ...compare);
  const name = join(dest, 'featured-' + id);
  const picture = bundle ? join(root, 'apps/desktop-pet/src/art/visitor/starbridge.png') : join(qa, 'scroll-day.png');
  const cover = ffmpeg(['-i', picture, '-vf', bundle ? 'scale=456:456,crop=456:360,pad=640:360:92:0:black@0' : 'scale=640:360:flags=lanczos',
    '-frames:v', '1', '-c:v', 'png', '-f', 'image2pipe']);
  writeFileSync(name + '.png', cover);
  copyFileSync(file, name + '.vxc');
  console.log('Checked', id);
}

try {
  const ids = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(entries);
  for (const id of ids) await prepare(id);
} finally {
  rmSync(work, { recursive: true });
}
