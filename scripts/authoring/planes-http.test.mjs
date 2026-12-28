import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

test('the optional HTTP adapter carries the same pixels and mask through both stages', {
  skip: process.platform === 'win32' && 'this example uses a Node shebang',
}, async t => {
  const project = await mkdtemp(join(tmpdir(), 'voxlet-planes-'));
  t.after(() => rm(project, { recursive: true, force: true }));
  const adapter = fileURLToPath(new URL('planes-http.mjs', import.meta.url));
  const image = fileURLToPath(new URL('../../examples/authoring/airmail/preview.png', import.meta.url));
  const requests = [];
  const server = createServer(async (req, res) => {
    let body = '';
    for await (const chunk of req) body += chunk;
    const input = JSON.parse(body);
    requests.push(input);
    const pixels = input.source;
    const protocol = input.protocol;
    res.end(JSON.stringify(input.stage === 'segment'
      ? { protocol, parts: [{ id: 'wing', role: 'wing', mask: pixels }] }
      : { protocol, fills: { wing: pixels } }));
  });
  await new Promise((resolve, reject) => server.on('error', reject).listen(0, '127.0.0.1', resolve));
  t.after(() => server.close());
  const { stdout } = await promisify(execFile)(process.env.VOXLET_BIN ?? 'target/debug/voxlet',
    ['entity', 'segment', image, '--id', 'plane', '--provider', adapter, '--inpaint', adapter,
      '--out', join(project, 'entity'), '--max-vxc-bytes', '1'],
    { env: { ...process.env, VOXLET_PLANES_URL: 'http://127.0.0.1:' + server.address().port, VOXLET_PLANES_TOKEN: '' } });
  assert.deepEqual(requests.map(r => r.stage), ['segment', 'inpaint']);
  assert.ok(requests[0].source.startsWith('iVBORw0KGgo'));
  assert.equal(requests[0].source, requests[1].source);
  assert.equal(requests[0].source, requests[1].parts[0].mask);
  const imported = JSON.parse(stdout);
  assert.equal(imported.provider_protocol, 'voxlet.planes/1');
  assert.ok(imported.warnings.length > 0);
  const { ink, inferred } = imported.source_point_counts.wing;
  assert.ok(ink > 0 && inferred > 0);
});
