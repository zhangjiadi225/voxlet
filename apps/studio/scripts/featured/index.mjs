// Normal preparation only decodes native scenes. --from-art rebuilds a
// selected scene from an external art directory for an authoring session.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ffmpeg, plate } from './images.mjs';
import { morpho } from './morpho.mjs';
import { installLibrary, readScene, writeLibrary } from './library.mjs';
import { sharedScenes, spiritScene, spirits } from '../../src/registries/featured/bestiary.ts';
import { qingqiu } from './models/qingqiu/index.mjs';
import { qingqiuCamera } from '../../src/registries/featured/qingqiu.ts';
import { portCamera } from '../../src/registries/featured/nightport.ts';
import { lake } from './models/qingqiu/lake.mjs';
import { sculpture } from './models/surface.mjs';
import { regalia, regaliaCamera } from './models/qingqiu/regalia.mjs';
import { backdrop, enamel } from './nocturne.mjs';
import { nightPort } from './models/night/index.mjs';

const studio = fileURLToPath(new URL('../..', import.meta.url));
const root = resolve(studio, '../..');
const cli = resolve(process.env.VOXLET_BIN || join(root, 'target/debug/voxlet'));
const dest = join(studio, 'public/playground');
const run = (...args) => execFileSync(cli, args, { stdio: ['ignore', 'ignore', 'inherit'] });
const study = (id, file) => JSON.parse(readFileSync(join(root, 'examples/styles', id, file + '.json')));
const entries = {
  'hibit-3d': { ms: 15570, build: () => ({
    source: enamel(study('hibit-3d', 'entity')), cast: study('hibit-3d', 'cast'),
    extra: { setting: () => backdrop(study('hibit-3d', 'setting/entity')) },
  }) },
  isometric: { ms: 420, camera: portCamera, build: nightPort },
  particle: { ms: 3120, build: () => ({
    source: morpho(study('particle', 'entity'), plate('morpho')), cast: study('particle', 'cast'),
  }) },
  anime: { ms: 1200, bundle: join(root, 'apps/desktop-pet/src/art/visitor/starbridge.vxc') },
  regalia: { ms: 720, camera: regaliaCamera, build: regalia },
  lake: { camera: qingqiuCamera, build: () => {
    // The library and opaque exports need an empty lake, without the perches or actors.
    const scene = sculpture('lake', 'Starfall Lake', qingqiuCamera);
    lake(scene, plate('lake'), true);
    return scene;
  } },
  ...Object.fromEntries([...spirits.map(s => s.id), 'lake'].map(id => [
    spiritScene(id),
    { camera: qingqiuCamera, build: () => qingqiu(id) },
  ])),
};
const fromArt = process.argv[2] === '--from-art';
mkdirSync(dest, { recursive: true });
mkdirSync(join(root, 'target'), { recursive: true });
const work = mkdtempSync(join(root, 'target/studio-featured-'));
const library = fromArt ? join(work, 'shared') : join(studio, 'art/featured/shared');
const authored = [];
async function prepare(id) {
  const { ms = 0, camera, bundle, build } = entries[id];
  const dir = join(work, id);
  mkdirSync(dir);
  const name = 'featured-' + id;
  const file = bundle ?? join(work, name + '.vxc');
  if (fromArt && !bundle) {
    const { source, cast, extra } = await build();
    for (const { directory } of Object.values(cast.assets)) {
      const json = join(dir, directory + '.json');
      writeFileSync(json, JSON.stringify(directory === 'base' ? source : extra[directory]()));
      run('entity', 'build', json, '--out', join(dir, directory));
    }
    run('entity', 'edit', dir, '--request', JSON.stringify({ mode: 'compose', output: 'scene', cast }));
    // Pay for denser surface tiers once at authoring time, before visual QA.
    const args = ['build', join(dir, 'scene/scene.vxc'), '--compact', '--out', file];
    if (sharedScenes.includes(id)) {
      const { storage } = JSON.parse(execFileSync(cli, [...args, '--json'], { maxBuffer: 8 << 20 }));
      authored.push({ id, bytes: readFileSync(file), storage });
    } else run(...args);
  } else if (sharedScenes.includes(id)) {
    writeFileSync(file, (await readScene(library, id)).bytes);
  }
  run('check', file);
  const qa = join(dir, 'qa');
  const compare = [];
  if (camera) {
    const config=join(dir,'cover.json');
    writeFileSync(config,JSON.stringify({
      frozen_camera:{projection:'orthographic',target:camera.target,yaw_deg:camera.yaw_rad*180/Math.PI,
        pitch_deg:camera.pitch_rad*180/Math.PI,ortho_height:camera.ortho_height_voxels,size:[960,540],parallax:0},
      frozen_render:{shading:'raw',detail:'full',outline:false,lod_bias:1,particle_budget:1500000,
        secondary_motion:false,auto_tour:false},
      views:[{view_id:'full',time_ms:ms,role:'fit'}],
    }));
    compare.push('--calibration-compare',config);
    compare.push('--shading','raw');
  }
  run('render-qa', file, '--out', qa, '--width', '960', '--height', '540', '--upscale', '1', '--transparent',
    '--gif-frames', '0', ...(bundle ? [] : ['--preset', 'study']), '--clip', 'idle', '--seek-ms', String(ms), ...compare);
  const picture = join(qa, 'scroll-day.png');
  const cover = id === 'lake' ? readFileSync(picture) : ffmpeg(['-i', picture,
    '-vf', 'scale=640:360:flags=lanczos', '-frames:v', '1', '-c:v', 'png', '-f', 'image2pipe']);
  writeFileSync(join(dest, name + '.png'), cover);
  if (!sharedScenes.includes(id)) copyFileSync(file, join(dest, name + '.vxc'));
  console.log('Checked', id);
}

try {
  const requested = process.argv.slice(fromArt ? 3 : 2);
  const ids = [...new Set(requested.length ? requested : Object.keys(entries))];
  const shared = sharedScenes.filter(id => ids.includes(id));
  for (const id of ids) {
    if (!Object.hasOwn(entries, id)) throw Error('Unknown Studio scene ' + id);
  }
  if (!fromArt) {
    const files = ids.filter(id => !entries[id].bundle && !sharedScenes.includes(id))
      .map(id => 'featured-' + id + '.vxc');
    if (files.length) execFileSync('tar', ['-xf', join(studio, 'art/featured/performances.tar.xz'), '-C', work, ...files]);
  }
  for (const id of ids) await prepare(id);
  if (shared.length) {
    if (fromArt) {
      // A different command-line order must not change the shared file names.
      authored.sort((a, b) => sharedScenes.indexOf(a.id) - sharedScenes.indexOf(b.id));
      await writeLibrary(library, authored);
    }
    installLibrary(library, dest, shared);
  }
} finally {
  rmSync(work, { recursive: true });
}
