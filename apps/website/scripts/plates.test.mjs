import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { readPreview } from '../../../scripts/authoring/preview-card.mjs';
import { loadEngine } from '../../../scripts/authoring/engine.mjs';
import { readPlate } from './plates.mjs';

const local = process.env.VOXLET_WASM_DIR || fileURLToPath(new URL('../wasm/', import.meta.url));
const Engine = await loadEngine(local);
const source = name => fileURLToPath(new URL('../assets/plates/' + name + '.vxc.br', import.meta.url));

test('each background retains its full canvas before WebGPU starts', () => {
  for (const name of ['harbor', 'horizon', 'islands']) {
    const { width, height, rgba } = readPlate(Engine, source(name));
    assert.deepEqual([width, height], [1672, 941], name);
    assert.equal(rgba.length, width * height * 4, name);
  }
});

test('the fallback sheet places every native exposure in its original cell', t => {
  const file = source('stride');
  const { width, height, rgba } = readPlate(Engine, file);
  assert.deepEqual([width, height], [4992, 4992]);
  const engine = Engine.createHeadless();
  t.after(() => engine.free());
  engine.loadVxc(readPreview(file));
  const pitch = width * 4;
  let index = 0;
  for (let y = 0; y < height; y += 384) {
    for (let x = 0; x < width; x += 384) {
      const pixels = engine.getFrameRgba(index++);
      for (let row = 0; row < 384; row++) {
        const offset = (y + row) * pitch + x * 4;
        const expected = pixels.subarray(row * 1536, (row + 1) * 1536);
        assert.deepEqual(rgba.subarray(offset, offset + 1536), expected);
      }
    }
  }
  assert.equal(index, 169);
});
