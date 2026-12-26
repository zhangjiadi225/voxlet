// node --test apps/studio/tests/scene.test.mjs
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const studio = new URL('../', import.meta.url);
const vite = await createServer({
  root: fileURLToPath(studio),
  configFile: false,
  server: { middlewareMode: true, ws: false, watch: null },
  optimizeDeps: { noDiscovery: true },
});
after(() => vite.close());
const { sceneTemplate, sceneCommand } = await vite.ssrLoadModule('/src/features/authoring/scene.ts');
const source = name => JSON.parse(readFileSync(new URL(`../../examples/authoring/${name}/entity.json`, studio)));
const version = { source: source('voxbot'), revision: '1234567890abcdef' };
const inspector = source('inspector');

test('the displayed template matches the command for one or two sources', () => {
  const single = sceneTemplate(version, 'front', 64);
  const { message } = sceneCommand(version, single, '');
  assert.equal(message.kind, 'step');
  assert.equal(message.command.revision, version.revision);
  assert.equal(message.command.cast.actors.right.asset, 'model');

  const duet = sceneTemplate(version, 'solid', 32, inspector);
  assert.deepEqual(duet.cast.assets.other, { directory: 'other', rep: 'solid' });
  assert.equal(duet.cast.actors.right.asset, 'other');
  assert.deepEqual(duet.cast.actors.right.position, [16, 0, 0]);
  assert.equal(duet.inspection.probes.gap.kind, 'separation');
  const pair = sceneCommand(version, duet, '', inspector);
  assert.equal(pair.message.kind, 'run');
  assert.deepEqual(pair.message.request.cast, duet.cast);
  assert.equal(pair.message.request.sources.other, inspector);
  assert.throws(() => sceneCommand(version, duet, JSON.stringify(single), inspector), /other/);
  assert.deepEqual(sceneTemplate(version, 'front', 32, source('flex')).inspection.probes, {});
});

test('custom aliases, actor bindings, revision pins and approvals reach the compiler unchanged', () => {
  const template = sceneTemplate(version, 'front', 64, inspector);
  const custom = structuredClone(template);
  custom.cast.assets.guest = { directory: 'other', rep: 'solid', revision: 'abcdef0123456789', require_approved: true };
  delete custom.cast.assets.other;
  custom.cast.actors.left = { asset: 'guest' };
  custom.cast.actors.right.asset = 'model';
  custom.inspection.probes = {};
  const scene = sceneCommand(version, template, JSON.stringify(custom), inspector);
  assert.deepEqual(scene.message.request.cast, custom.cast);
  assert.deepEqual(scene.message.request.inspection, custom.inspection);
  assert.ok(scene.mixed && scene.surface);
});

const glue = new URL('wasm/voxlet_ffi.js', studio);
const binary = new URL('wasm/voxlet_ffi_bg.wasm', studio);
const skip = (!existsSync(glue) || !existsSync(binary)) && 'Run VOXLET_SKIP_VIDEO_DOWNLOAD=1 pnpm run playground --build-only';
test('the compiler rejects stale or unapproved references to the second source', { skip }, async () => {
  const wasm = await import(glue.href);
  await wasm.default({ module_or_path: readFileSync(binary) });
  const template = sceneTemplate(version, 'front', 64, inspector);
  const compose = constraint => {
    const custom = { cast: {
      id: 'guest', assets: { other: { directory: 'other', rep: 'front', ...constraint } },
      actors: { right: { asset: 'other' } },
    } };
    const { message } = sceneCommand(version, template, JSON.stringify(custom), inspector);
    wasm.authorEntity(JSON.stringify(message.request)).free();
  };
  assert.throws(() => compose({ revision: '0000000000000000' }), /requested revision unavailable/);
  assert.throws(() => compose({ require_approved: true }), /no project approval/);
});
