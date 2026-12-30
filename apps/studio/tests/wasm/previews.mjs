import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';
import { studioPreviews } from '../../scripts/previews.mjs';

function chunks(png, name) {
  const result = [];
  for (let i = 8; i < png.length; i += png.readUInt32BE(i) + 12) {
    if (png.toString('ascii', i + 4, i + 8) === name) {
      result.push(png.subarray(i + 8, i + 8 + png.readUInt32BE(i)));
    }
  }
  return result;
}

test('Studio emits only interface cards and preserves star transparency', async () => {
  const plugin = studioPreviews(fileURLToPath(new URL('../../wasm/', import.meta.url)));
  const files = new Map();
  await plugin.generateBundle.call({ emitFile: ({ fileName, source }) => files.set(fileName, source) });

  assert.deepEqual([...files.keys()].sort(), [
    'media/placeholder-video-particle.png', 'media/placeholder-voxel-3d.png',
    'media/placeholder-vxc-bundle.png', 'media/stars.png',
  ]);
  for (const file of files.values()) assert.equal(chunks(file, 'acTL').length, 0);

  const stars = files.get('media/stars.png');
  const rows = inflateSync(Buffer.concat(chunks(stars, 'IDAT')));
  const stride = stars.readUInt32BE(16) * 4 + 1;
  const alpha = new Set();
  for (let y = 0; y < rows.length; y += stride) {
    assert.equal(rows[y], 1); // PNG Sub stores differences from the previous pixel
    let value = 0;
    for (let i = y + 4; i < y + stride; i += 4) {
      value = (value + rows[i]) & 255;
      alpha.add(value);
    }
  }
  assert.deepEqual(alpha, new Set([0, Math.round(0.42 * 255), Math.round(0.65 * 255)]));
});
