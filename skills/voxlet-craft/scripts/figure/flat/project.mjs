// All writes go to a fresh copy. The active revision never advances.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { crc32 } from 'node:zlib';
import { rgbaPng } from '../rgba-png.mjs';

export const read = path => JSON.parse(readFileSync(path, 'utf8'));
export const save = (path, data) => writeFileSync(path, JSON.stringify(data, null, 2) + '\n', { flag: 'wx' });

export function margin(w, h) {
  // Keep optional padding within the live canvas byte budget (256 MiB)
  // and the default 8192 texture extent. Never crop or resize the tile.
  const span = Math.max(w,h);
  return Math.max(0, Math.min(Math.ceil(span*.15), Math.floor((8191-span)/2)));
}

export async function drawing(bytes, decode) {
  if (bytes.length < 33 || bytes.toString('hex', 0, 8) !== '89504e470d0a1a0a' ||
      bytes.toString('ascii', 12, 16) !== 'IHDR') throw Error('Expected a PNG');
  const w = bytes.readUInt32BE(16), h = bytes.readUInt32BE(20);
  if (bytes[24] > 8) throw Error('Export an 8-bit source without changing its color space');
  const tags = [];
  for (let i = 8; i < bytes.length;) {
    if (i+12 > bytes.length) throw Error('Invalid PNG chunk');
    const name = bytes.toString('ascii', i+4, i+8);
    const end = i+12+bytes.readUInt32BE(i);
    if (end > bytes.length || crc32(bytes.subarray(i+4, end-4)) !== bytes.readUInt32BE(end-4))
      throw Error('Invalid PNG chunk');
    if (name === 'acTL') throw Error('Expected a single static frame');
    if (['gAMA', 'cHRM', 'sRGB', 'iCCP', 'cICP'].includes(name)) tags.push(bytes.subarray(i, end));
    i = end;
  }
  if (bytes[25] !== 6) {
    // Preserve the engine's color checks across palette or gray expansion.
    const rgba = await decode();
    const expanded = rgbaPng(w, h, Buffer.from(rgba, 'base64'));
    bytes = Buffer.concat([expanded.subarray(0, 33), ...tags, expanded.subarray(33)]);
  }
  // Leave the source tile and all its pixels untouched, including edge-to-edge
  // artwork. Coordinates in the report are in the expanded source canvas.
  const pad = margin(w,h);
  const canvas = [w + 2*pad, h + 2*pad];
  const source = { schema_version: 5, entity_id: 'subject', license: 'Local study. Source rights retained.',
    parts: { art: { role: 'drawing' } },
    representations: { front: { kind: 'pixels', canvas,
      live: { tiles: { paper: { origin: [pad, pad], png: bytes.toString('base64') } },
        layers: [{ part: 'art', pivot: canvas.map(v => v/2), frames: ['paper'], sampling: 'linear' }] } } } };
  return { source, pad };
}

export function project(cli, dir, source, rep, render) {
  const root = join(dir, 'project');
  const run = args => execFileSync(resolve(cli), args,
    { maxBuffer: 96 * 1024 * 1024, stdio: ['ignore', 'pipe', 'pipe'] });
  const json = args => JSON.parse(run(args));
  function edit(id, data) {
    const file = join(dir, id + '.request.json');
    save(file, data);
    const result = json(['entity', 'edit', root, '--request', file]);
    save(join(dir, id + '.json'), result);
    return result;
  }
  const initial = edit('base', { mode: 'create', source });
  const revision = initial.revision;
  const sourceFile = rev => join(root, 'sources', rev + '.json');
  const base = { revision, file: sourceFile(revision), build: initial.build };
  function prove(id, { build, revision: expected }) {
    const view = build.representations[rep];
    assert.equal(view?.key, rep, 'Missing selected view');
    assert.equal(view.asset.revision, expected, 'Stale compiled drawing');
    const scene = join(root, view.vxc_path);
    const pack = join(root, view.asset.pack_path);
    for (const path of [scene, pack]) {
      const result = json(['check', path, '--json']);
      assert.ok(result.ok, 'Invalid scene or pack');
    }
    if (render) {
      run(['render-qa', scene, '--out', join(dir, id), '--clip', '__rest',
        '--width', '600', '--height', '600', '--upscale', '1', '--seek-ms', '0', '--gif-frames', '1']);
    }
    return { scene: view.vxc_path, checked: true,
      gpu: render ? id + '/scroll-day.png' : undefined };
  }
  function draft(id, tasks) {
    const request = { mode: 'shape_trial', base_revision: revision, operation_id: id, tasks };
    const result = edit(id, request);
    assert.equal(result.active_revision, revision);
    assert.ok(result.entry.eligible && result.entry.state === 'draft', 'Ineligible trial');
    const candidate = result.entry.candidate_revision;
    const { build } = read(join(root, 'records', result.entry.candidate + '.json'));
    return { revision: candidate, file: sourceFile(candidate), build, id };
  }
  function query({ revision: expected, id }, task) {
    const req = { op: 'shape_math', task };
    const result = json(['entity', 'query', root, '--request', JSON.stringify(req), ...(id ? ['--draft', id] : [])]);
    assert.equal(result.revision, expected, 'Stale drawing revision');
    return result.evidence;
  }
  function profile(state, part, bounds) {
    const sample = bounds ? { rows: Array.from({ length: bounds[3]-bounds[1] }, (_,i) => i+bounds[1]),
      row_alpha_min: 128 } : {};
    return query(state, { kind: 'layer_profile', input: { rep, part, ...sample } });
  }
  function evaluate(task) {
    const req = { op: 'shape_math', task };
    return json(['entity', 'query', '-', '--request', JSON.stringify(req)]).evidence;
  }
  return { base, prove, draft, evaluate, profile, query };
}
