import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { readCards } from '../../../examples/packs/shanhai-dex/cards.mjs';
import { BESTIARY_MOTION, BESTIARY_FRAME_COUNT, bestiaryClips } from '../src/registries/bestiaryMotion.ts';
import { originals } from '../scripts/bestiary/ink.mjs';
import { cast } from '../scripts/bestiary/landmarks.mjs';
import { margin, crown } from '../scripts/bestiary/parts.mjs';
import { perform } from '../scripts/bestiary/perform.mjs';

const creatures = fileURLToPath(new URL('../../../examples/packs/shanhai-dex/creatures/', import.meta.url));
const read = path => JSON.parse(readFileSync(path));
const clips = bestiaryClips('awake.png', 'asleep.png');

test('the Studio clock covers all seven states of every original creature rig', () => {
  assert.equal(Object.keys(cast).length, 10);
  assert.equal(clips.length, 7);
  assert.equal(clips.reduce((n, c) => n + c.frames, 0), BESTIARY_FRAME_COUNT);
  assert.deepEqual(clips.filter(c => c.previewGif === 'asleep.png').map(c => c.id), ['sleep']);
  for (const id of Object.keys(cast)) {
    const dir = join(creatures, id);
    const pack = read(join(dir, 'pack.json'));
    const rig = read(join(dir, pack.rigs[0]));
    assert.deepEqual(rig.clips.map(c => c.id), clips.map(c => c.id));
    const scene = read(join(dir, 'scene.json'));
    assert.deepEqual(scene.packs, ['./pack.vxpack']);
    assert.ok(readFileSync(join(dir, scene.packs[0])).length > 0);
    assert.equal(pack.cards[0].indexed_delta, false);
    assert.equal(scene.actors[0].id, 'hero_sprite');
    for (const { id, frames, durationMs } of BESTIARY_MOTION) {
      assert.ok(frames >= 16 && durationMs > 0);
      const track = rig.clips.find(c => c.id === id).tracks.find(t => t.bone_id === 'sprite_body');
      assert.equal(track.keyframes[0].easing, 'StepHold');
    }
  }
});

// These are actual support patches on the original drawings. Kun floats.
const soles = { jiuwei: 74, bifang: 44, danfeng: 58, feiyi: 76, huodou: 62,
  yinglong: 67, dijiang: 51, feifei: 86, baize: 63 };
const decoderMissing = spawnSync('ffmpeg', ['-version']).error?.code === 'ENOENT';
test('the baked poses are unique, feet stay planted and jumps clear the floor', {
  skip: decoderMissing && 'Requires FFmpeg, as used by Studio asset preparation',
}, () => {
  for (const [id, rig] of Object.entries(cast)) {
    const { pack, images } = readCards(id);
    assert.equal(images.size, 22, id);
    const drawings = originals(images, pack.cards[0]);
    const { frames, width } = perform(id, drawings);
    assert.equal(frames.length, BESTIARY_FRAME_COUNT, id);
    assert.equal(new Set(frames.map(f => f.toString('base64'))).size, frames.length, id);
    if (id === 'kun') continue;
    const x = soles[id], y = rig.floor - 2;
    const start = 4 * (x-3 + y*drawings[0].width);
    const ink = Buffer.from(drawings[0].pixels.buffer).subarray(start, start + 7*4);
    assert.ok(ink.some(Boolean), id);
    const offset = 4 * (margin + x-3 + (crown + y)*width);
    let first = 0;
    for (const { id: state, frames: count } of BESTIARY_MOTION) {
      const loop = frames.slice(first, first + count);
      if (['idle', 'talking', 'error'].includes(state)) {
        for (const frame of loop) assert.deepEqual(frame.subarray(offset, offset+ink.length), ink, id+' '+state);
      } else if (state === 'celebrate') {
        const apex = loop[Math.floor(count*.46)];
        for (let row = -7; row <= 2; row++) {
          const i = offset + row*width*4;
          assert.equal(apex.subarray(i, i+ink.length).some(Boolean), false, id);
        }
      }
      first += count;
    }
  }
});
