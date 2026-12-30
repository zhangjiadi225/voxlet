import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { copyFile, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const unix = { skip: process.platform === 'win32' && 'this example uses a Node shebang' };
const adapter = fileURLToPath(new URL('planes-http.mjs', import.meta.url));
const cli = process.env.VOXLET_BIN ?? 'target/debug/voxlet';

async function importWithServer(t, reply, manifest) {
  const project = await mkdtemp(join(tmpdir(), 'voxlet-planes-'));
  t.after(() => rm(project, { recursive: true, force: true }));
  const requests = [];
  const server = createServer(async (req, res) => {
    let body = '';
    for await (const chunk of req) body += chunk;
    const input = JSON.parse(body);
    requests.push(input);
    res.end(JSON.stringify({ protocol: input.protocol, ...reply(input) }));
  });
  await new Promise((resolve, reject) => server.on('error', reject).listen(0, '127.0.0.1', resolve));
  t.after(() => server.close());
  // A bright centre with a dark rim exercises both known and missing pixels.
  const recipe = join(project, 'mask.json');
  await writeFile(recipe, JSON.stringify({ id: 'wing', palette: { x: '#ffffff', b: '#000000' },
    frames: [['bbbb', 'bxxb', 'bxxb', 'bbbb']], padding: 0 }));
  const pack = join(project, 'pack');
  await promisify(execFile)(cli, ['craft-pixel', recipe, '--out-pack', pack, '--out-scene', join(project, 'scene')]);
  const image = join(pack, 'cards/wing_f00.png');
  const parts = join(project, 'planes.json');
  if (manifest) {
    await copyFile(image, join(project, 'art.png'));
    await writeFile(parts, JSON.stringify(manifest));
  }
  const source = manifest ? ['--parts', parts] : ['--provider', adapter];
  const { stdout } = await promisify(execFile)(cli,
    ['entity', 'segment', image, '--id', 'plane', ...source, '--inpaint', adapter,
      '--out', join(project, 'entity'), '--max-vxc-bytes', '1'],
    { env: { ...process.env, VOXLET_PLANES_URL: 'http://127.0.0.1:' + server.address().port, VOXLET_PLANES_TOKEN: '' } });
  return { requests, imported: JSON.parse(stdout) };
}

test('the optional HTTP adapter carries the same pixels and mask through both stages', unix, async t => {
  const { requests, imported } = await importWithServer(t, input => input.stage === 'segment'
    ? { parts: [{ id: 'wing', role: 'wing', mask: input.source }] }
    : { fills: { wing: input.source } });
  assert.deepEqual(requests.map(r => r.stage), ['segment', 'inpaint']);
  assert.ok(requests[0].source.startsWith('iVBORw0KGgo'));
  assert.equal(requests[0].source, requests[1].source);
  assert.equal(requests[0].source, requests[1].parts[0].mask);
  assert.equal(requests[1].targets, undefined);
  assert.equal(imported.provider_protocol, 'voxlet.planes/1');
  assert.ok(imported.warnings.length > 0);
  const { ink, inferred } = imported.source_point_counts.wing;
  assert.ok(ink > 0 && inferred > 0);
});

test('reviewed masks and layers send only an inpainting request with PNG bytes', unix, async t => {
  const { requests, imported } = await importWithServer(t, input => ({ fills: { rear: input.source } }), {
    protocol: 'voxlet.planes/1',
    parts: [
      { id: 'rear', role: 'background' },
      { id: 'wing', role: 'wing', image: 'art.png', mask: 'art.png' },
    ],
    targets: { rear: 'art.png' },
  });
  assert.deepEqual(requests.map(r => r.stage), ['inpaint']);
  const [input] = requests;
  assert.deepEqual(input.size, [4, 4]);
  assert.equal(input.source, input.parts[1].image);
  assert.equal(input.targets.rear, input.parts[1].mask);
  for (const file of [input.source, input.parts[0].mask, input.targets.rear]) {
    assert.ok(file.startsWith('iVBORw0KGgo'));
  }
  const { rear, wing } = imported.source_point_counts;
  assert.ok(rear.ink > 0 && wing.ink > 0);
  assert.equal(rear.inferred, wing.ink);
  assert.deepEqual(imported.inpaint_counts.rear, {
    requested: wing.ink, applied: wing.ink, discarded: rear.ink,
  });

  await t.test('a segmenter can provide the same explicit targets', async t => {
    const parts = input.parts.map(({ id, role, mask }) => ({ id, role, mask }));
    const automatic = await importWithServer(t, request => request.stage === 'segment'
      ? { parts, targets: input.targets }
      : { fills: { rear: request.source } });
    assert.deepEqual(automatic.requests.map(r => r.stage), ['segment', 'inpaint']);
    assert.deepEqual(automatic.requests[1].targets, input.targets);
    assert.deepEqual(automatic.imported.inpaint_counts, imported.inpaint_counts);
    assert.deepEqual(automatic.imported.source_point_counts, imported.source_point_counts);
  });
});
