import assert from 'node:assert/strict';
import { test } from 'node:test';
import { study, withVision } from '../../../skills/voxlet-craft/scripts/auto-figure.mjs';

test('the shared entry point rejects incompatible or missing goals before creating any project', async () => {
  for (const p of [
    { file: 'image.png' }, { file: 'asset.glb', heads: NaN }, { file: 'asset.glb', heads: 0 },
    { file: 'asset.glb', eyes: 1.08, heads: 2.3 }, { file: 'asset.glb', rep: 'front', heads: 2.3 },
    { file: 'image.png', eyes: 1.08, measureOnly: true },
  ]) await assert.rejects(study(p), /full body/);
  for (const p of [
    { heads: 2.3 }, { eyes: .5 }, {}, { eyes: 1, heads: 2.3 },
  ]) await assert.rejects(study({ file: 'layers.json', ...p }), /layered portrait/);
  await assert.rejects(study({ file: 'image.png', heads: 2.3, resolution: 50 }), /Resolution/);
  await assert.rejects(study({ file: 'texture.jpeg', heads: 2.3 }), /PNG, GLB/);
});

test('a missing vision worker cannot conceal a primary failure or produce a measurement', async () => {
  const missing = { python: '/absent-voxlet-vision-test/executable', models: '.' };
  await assert.rejects(withVision(missing, () => { throw Error('Original error'); }), /Original error/);
  await assert.rejects(withVision(missing, read => read('test.png')), /ENOENT|stopped/);
  await assert.rejects(withVision(missing, () => 'unverified'), /ENOENT|Vision process failed/);
  await assert.rejects(withVision({}, () => {}), /Supply/);
});
