import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildReader, readCards } from '../../../../examples/packs/shanhai-dex/cards.mjs';
import { BESTIARY_MOTION, BESTIARY_FRAME_COUNT } from '../../src/registries/bestiaryMotion.ts';
import { originals } from './ink.mjs';
import { cast } from './landmarks.mjs';
import { perform } from './perform.mjs';

const studio = fileURLToPath(new URL('../..', import.meta.url));
const root = resolve(studio, '../..');
const cli = resolve(process.env.VOXLET_BIN || join(root, 'target/debug/voxlet'));
const read = file => JSON.parse(readFileSync(file, 'utf8'));
const run = (...args) => execFileSync(cli, args, { stdio: ['ignore', 'ignore', 'inherit'] });
const scratch = join(root, 'target');
mkdirSync(scratch, { recursive: true });
const previews = join(studio, 'public/playground');
mkdirSync(previews, { recursive: true });

function prepare(id, dir) {
  const { source, pack, images } = readCards(id);
  const stage = read(join(source, 'scene.json'));
  stage.packs = ['./pack.json'];
  const rig = read(join(source, pack.rigs[0]));
  const [body, ...auras] = pack.cards;
  const drawings = originals(images, body);
  if (id === 'jiuwei') {
    writeFileSync(join(previews, 'shanhai-jiuwei-sample.png'), images.get(body.frames[0]));
  }
  const { width, height, frames } = perform(id, drawings);
  mkdirSync(join(dir, 'cards'), { recursive: true });
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', width+'x'+height,
    '-i', 'pipe:0', '-start_number', '0', join(dir, 'cards/%03d.png')], { input: Buffer.concat(frames) });
  body.frames = frames.map((_, i) => 'cards/' + String(i).padStart(3, '0') + '.png');
  body.file = body.frames[0];
  // The source pack preserves true colour for the rig. The prepared Studio
  // performance uses its existing compact indexed animation codec.
  body.indexed_delta = true;
  for (const card of auras) writeFileSync(join(dir, card.file), images.get(card.file));

  // Wide pets' light orbits run off the edges of the original square view.
  // Keep a voxel of room for them, with the same centre and camera paths.
  let radius = 0;
  for (const bone of rig.bones) {
    if (bone.id === 'sprite_body') continue;
    const halfWidth = bone.visual.PixelCard.size_voxels[0] / 2;
    for (const clip of rig.clips) {
      const track = clip.tracks.find(t => t.bone_id === bone.id);
      for (const key of track.keyframes) {
        radius = Math.max(radius, Math.abs(bone.rest_offset[0] + key.translation[0]) + halfWidth);
      }
    }
  }
  for (const view of [...stage.camera_presets, ...stage.scroll_tour]) {
    view.ortho_height_voxels = Math.max(view.ortho_height_voxels, Math.ceil(2 * (radius + 1)));
  }

  // Only the body gets new drawings, a padded canvas and a new clock.
  const visual = rig.bones.find(b => b.id === 'sprite_body').visual.PixelCard;
  visual.size_voxels[0] *= width / drawings[0].width;
  visual.size_voxels[1] *= height / drawings[0].height;
  let first = 0;
  for (const { id, frames, durationMs } of BESTIARY_MOTION) {
    const clip = rig.clips.find(c => c.id === id);
    const track = clip.tracks.find(t => t.bone_id === 'sprite_body');
    const rest = track.keyframes[0];
    clip.duration_ms = durationMs;
    track.keyframes = Array.from({ length: frames+1 }, (_, i) => ({
      ...rest, t: i/frames, frame_index: first + i%frames,
    }));
    first += frames;
  }
  stage.meta.description = pack.meta.description =
    `ShanHai VoxDex · Studio · ${BESTIARY_FRAME_COUNT} drawings, ${BESTIARY_MOTION.length} actions and two emissive auras.`;
  pack.rigs = ['body.rig.json'];
  for (const [name, object] of [['scene', stage], ['pack', pack], ['body.rig', rig]]) {
    writeFileSync(join(dir, name + '.json'), JSON.stringify(object));
  }
  const file = join(dir, 'scene.vxc');
  run('build', join(dir, 'scene.json'), '--compact', '--out', file);
  run('check', file);
  // Keep preview and stage on the same transparent artwork. The workbench
  // places both over its lake at the actual viewport aspect ratio.
  const out = join(dir, 'preview');
  run('render-qa', file, '--out', out, '--width', '480', '--height', '480',
    '--preset', 'sprite_overview', '--upscale', '1', '--clip', 'idle', '--seek-ms', '360',
    '--gif-frames', '0', '--transparent');
  copyFileSync(join(out, 'scroll-day.png'), join(previews, 'shanhai-' + id + '.png'));
  copyFileSync(join(out, 'scroll-night.png'), join(previews, 'shanhai-' + id + '.night.png'));
  copyFileSync(file, join(studio, 'public/shanhai-' + id + '.vxc'));
  console.log('Checked', id, frames.length, 'drawings');
}

buildReader();
const work = mkdtempSync(join(scratch, 'studio-creatures-'));
try {
  for (const id of Object.keys(cast)) prepare(id, join(work, id));
} finally {
  rmSync(work, { recursive: true, force: true });
}
