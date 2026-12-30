import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { release, tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { renderPreview } from '../../examples/preview.mjs';

const mac = { skip: (process.platform !== 'darwin' || parseInt(release(), 10) < 23) && 'requires macOS 14+' };
const cli = process.env.VOXLET_BIN ?? 'target/debug/voxlet';
const adapter = fileURLToPath(new URL('planes-vision.swift', import.meta.url));
const run = promisify(execFile);

async function segment(t, fixture, options) {
  const dir = await mkdtemp(join(tmpdir(), 'voxlet-vision-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const image = join(dir, 'preview.png');
  renderPreview(fixture, image);
  const project = join(dir, 'entity');
  const flags = join(dir, 'options.json');
  await writeFile(flags, JSON.stringify(options));
  return { project, importProject: async () => {
    const { stdout } = await run(cli, ['entity', 'segment', image, '--id', 'subject', '--license', 'MIT',
      '--provider', adapter, '--inpaint', adapter, '--out', project, '--options', flags, '--max-vxc-bytes', '1']);
    return JSON.parse(stdout);
  } };
}

test('Vision segments opaque artwork and infers only the hidden background', mac, async t => {
  const { project, importProject } = await segment(t, 'anime', { labels: ['people'] });
  const result = await importProject();
  assert.equal(result.provider_protocol, 'voxlet.planes/1');
  assert.ok(result.warnings.length > 0);
  const { background, ...subjects } = result.source_point_counts;
  const asset = result.build.representations.dots.asset;
  assert.ok(background.ink > 0);
  assert.ok(Object.keys(subjects).length > 0);
  let visible = 0;
  for (const [id, counts] of Object.entries(subjects)) {
    // System classifier results may change with macOS.
    assert.match(id, /^(people|foreground)_\d+$/);
    assert.ok(id.startsWith(asset.parts[id].role + '_'));
    assert.ok(counts.ink > 0);
    assert.equal(counts.inferred, undefined);
    visible += counts.ink;
  }
  assert.equal(background.ink + visible, 832 * 468);
  assert.equal(background.inferred, visible);
  for (const path of [result.build.primary_vxc_path, asset.pack_path]) {
    const { stdout } = await run(cli, ['check', join(project, path), '--json']);
    assert.equal(JSON.parse(stdout).ok, true);
  }
});

test('transparent cutouts keep distinct IDs and receive no guessed backing', mac, async t => {
  const { importProject } = await segment(t, 'airmail', { labels: [] });
  const { source_point_counts: counts } = await importProject();
  assert.ok(counts.foreground_1.ink > 0);
  assert.ok(counts.foreground_2.ink > 0);
  for (const part of Object.values(counts)) assert.equal(part.inferred, undefined);
});

test('invalid mask confidence stops before project creation', mac, async t => {
  const { project, importProject } = await segment(t, 'airmail', { threshold: 2 });
  await assert.rejects(importProject, /expected threshold/);
  assert.equal(existsSync(project), false);
});
