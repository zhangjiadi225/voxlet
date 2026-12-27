import assert from 'node:assert/strict';
import { test } from 'node:test';
import { captureCanvasPng, resolveExportDimensions } from '../src/features/exporter/webVideoRecorder.ts';

test('a transparent PNG keeps odd preview dimensions without padding or scaling', async t => {
  const source = { width: 243, height: 487 };
  const drawn = [];
  const context = {
    clearRect: (...rect) => drawn.push(rect),
    drawImage: (...args) => drawn.push(args),
  };
  const target = {
    getContext: () => context,
    toBlob: (done, type) => done(new Blob([], { type })),
  };
  globalThis.document = { createElement: () => target };
  t.after(() => { delete globalThis.document; });
  const png = await captureCanvasPng(source, 243, 487, true);
  assert.equal(png.type, 'image/png');
  assert.deepEqual([target.width, target.height], [243, 487]);
  assert.deepEqual(drawn, [[0, 0, 243, 487], [source, 0, 0, 243, 487, 0, 0, 243, 487]]);
  assert.deepEqual(resolveExportDimensions('1:1', 243), { width: 244, height: 244 });
});
