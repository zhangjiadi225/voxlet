import assert from 'node:assert/strict';
import { test } from 'node:test';
import { omitUnusedPlayer } from './wasm.mjs';

test('remove only an unreferenced SDK player, including when a worker uses it', () => {
  const binary = (name, dir) => ({
    type: 'asset', fileName: 'assets/' + name + '.wasm',
    originalFileNames: ['../../' + dir + '/wasm/voxlet_ffi_bg.wasm'],
  });
  const slim = binary('slim', 'packages/web');
  const full = binary('full', 'apps/website');
  const build = entry => {
    const output = { [slim.fileName]: slim, [full.fileName]: full, 'app.js': entry };
    omitUnusedPlayer().generateBundle({}, output);
    assert.equal(output[full.fileName], full);
    return output[slim.fileName];
  };
  assert.equal(build({ type: 'chunk', code: 'load("assets/full.wasm")' }), undefined);
  assert.equal(build({ type: 'chunk', code: 'load("./slim.wasm")' }), slim);
  assert.equal(build({
    type: 'asset', fileName: 'worker.js', originalFileNames: [], source: Buffer.from('load("./slim.wasm")'),
  }), slim);
});
