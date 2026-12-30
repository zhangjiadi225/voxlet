import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { checkClock, measureComparison } from '../scripts/prepare-video-showcase.mjs';

test('the comparison requires a complete silent loop at the source resolution and frame times', () => {
  const streams = [{ codec_type: 'video', width: 960, height: 540, duration: '4.920000' }];
  const frames = Array.from({ length: 123 }, (_, i) => ({ pts_time: (i / 25).toFixed(6) }));
  checkClock({ streams, frames });
  assert.throws(() => checkClock({ streams: [...streams, { codec_type: 'audio' }], frames }));
  assert.throws(() => checkClock({ streams, frames: frames.slice(1) }));
  frames[64] = frames[63];
  assert.throws(() => checkClock({ streams, frames }));
});

test('only certify an actual dense render and measured quality of the final tracks', () => {
  const render = 'aligned_dense=123, gaussian_splat=0, source_ref=0, composite=0, particles=63763200';
  const quality = 'SSIM Y:0.987000 All:0.991234 (22.44)\nPSNR y:44.9 average:45.2 min:40.2';
  assert.deepEqual(measureComparison(render, quality), { particlesPerFrame: 518400, psnrDb: 45.2, ssim: .991234 });
  assert.throws(() => measureComparison(render.replace('source_ref=0', 'source_ref=1'), quality));
  assert.throws(() => measureComparison(render.replace('63763200', '123'), quality));
  assert.throws(() => measureComparison(render, ''));
});

test('an existing custom video catalogue is not rebuilt or overwritten', () => {
  const target = fileURLToPath(new URL('../../../target/', import.meta.url));
  mkdirSync(target, { recursive: true });
  const dir = mkdtempSync(join(target, 'video-library-'));
  try {
    const file = join(dir, 'manifest.json');
    const original = JSON.stringify({ items: [{ id: 'private', sourceUrl: 'film.mp4', particleUrl: 'out.mp4' }] });
    writeFileSync(file, original);
    execFileSync(process.execPath, [fileURLToPath(new URL('../scripts/prepare-video-showcase.mjs', import.meta.url))], {
      env: { ...process.env, VOXLET_BIN: join(dir, 'missing'), VOXLET_VIDEO_SHOWCASE_DIR: dir },
    });
    assert.equal(readFileSync(file, 'utf8'), original);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
