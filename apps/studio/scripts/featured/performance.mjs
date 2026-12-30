// Compile the same art direction as interactive playback without DOM, screenshots
// or a GPU. Native render-video owns every draw and every pixel of the result.
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodeVoxletPacket, stepObserved } from '@voxlet/web/runtime';
import init, { WasmVoxletEngine } from '../../wasm/voxlet_ffi.js';
import { openShow } from '../../src/features/playground/direction/show.ts';
import { spiritScene, spirits } from '../../src/registries/featured/bestiary.ts';
import { readScene } from './library.mjs';

const [name, destination, rate = '30', w = '1280', h = '720'] = process.argv.slice(2);
const fps = Number(rate), width = Number(w), height = Number(h);
const root = fileURLToPath(new URL('../../', import.meta.url));
const art = join(root, 'public', 'playground');
const spirit = name === 'lake' || spirits.some(s => s.id === name) ? name : undefined;
const id = spirit ? 'qingqiu' : name;
const file = spirit ? spiritScene(spirit) : name;
if (!['particle', 'anime', 'isometric', 'hibit-3d', 'qingqiu'].includes(id) || !destination ||
    ![fps, width, height].every(Number.isInteger) || fps < 1 || fps > 120 ||
    Math.min(width, height) < 16 || Math.max(width, height) > 8192) {
  throw Error('Usage: node scripts/featured/performance.mjs particle|anime|isometric|hibit-3d|jiuwei|lake|<spirit> OUT_DIR [fps width height]');
}
const dir = resolve(destination);
const out = join(dir, file + '.json');
const scene = join(dir, file + '.vxc');
if (existsSync(scene) || existsSync(out)) throw Error('Choose an unused output name');
const bytes = id === 'qingqiu' ? (await readScene(art, file)).bytes : readFileSync(join(art, 'featured-' + file + '.vxc'));
await init({ module_or_path: readFileSync(join(root,'wasm','voxlet_ffi_bg.wasm')) });
const engine = WasmVoxletEngine.createHeadless();
let step = { dtMs: 0 };
const player = {
  getInspectionMeta: () => JSON.parse(engine.getInspectionMetaJson()),
  getActorPose: actor => JSON.parse(engine.getActorPoseJson(actor, '')),
  sendPacket(packet) {
    const wire = encodeVoxletPacket(packet);
    engine.sendPacket(wire);
    (step.packets ??= []).push(JSON.parse(wire));
  },
  sendEffectCommand(command) {
    engine.checkEffectCommand(JSON.stringify(command));
    (step.effects ??= []).push(command);
  },
  setViewEffects(batch) {
    if (batch?.count) step.viewEffects = Array.from(batch.packed());
  },
};
let fd;
try {
  engine.loadVxc(bytes);
  engine.resize(width, height);
  const show = openShow(player, id, spirit);
  mkdirSync(dir, { recursive: true });
  fd = openSync(out, 'wx');
  const header = { version: 1, fps, width, height, upscale: 1, transparent: true };
  writeFileSync(fd, JSON.stringify(header).slice(0,-1) + ',"frames":[');
  // Frame i owns [i / fps, (i+1) / fps). An extra endpoint would extend the clip.
  const count = Math.ceil(show.duration * fps);
  for (let i = 0; i < count; i++) {
    const t = i / fps;
    step.dtMs = i === 0 ? 0 : 1000 / fps;
    const compose = show.sample(i === 0 ? -1 : (i - 1) / fps, t, width, height);
    if (compose) {
      const { frame } = stepObserved(engine, step.dtMs);
      if (!frame) throw Error('Failed to sample frame ' + i);
      player.setViewEffects(compose(frame));
    } else engine.stepDeterministic(step.dtMs);
    writeFileSync(fd, (i ? ',\n' : '') + JSON.stringify(step));
    step = {};
  }
  writeFileSync(fd, ']}\n');
  closeSync(fd);
  fd = undefined;
  try {
    writeFileSync(scene, bytes, {flag:'wx'});
  } catch (error) {
    unlinkSync(out);
    throw error;
  }
  console.log(JSON.stringify({scene, performance: out, frames: count, fps, width, height}));
} finally {
  if (fd !== undefined) {
    closeSync(fd);
    unlinkSync(out);
  }
  engine.free();
}
