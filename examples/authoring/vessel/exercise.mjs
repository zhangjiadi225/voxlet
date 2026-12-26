// Select, sculpt and paint a raw point sheet. Keep the reviewed source separate
// from the trial. Every input and output is local to a fresh example directory.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const [exe = 'voxlet', parent = tmpdir(), option] = process.argv.slice(2);
if (option && option !== '--render') throw new Error('Use exercise.mjs <voxlet> <output-parent> [--render]');
mkdirSync(parent, { recursive: true });
const work = mkdtempSync(join(resolve(parent), 'vessel-'));
const project = join(work, 'jug');
const source = join(work, 'source.json');
const policy = join(work, 'policy.json');
const trial = join(work, 'trial.json');
const id = 'decorate';
const render = option === '--render';
const run = (...args) => execFileSync(exe, args, { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
const query = (request, draft) => JSON.parse(run('entity', 'query', project,
  '--request', JSON.stringify(request), ...(draft ? ['--draft', draft] : [])));
const pick = (origin, direction, draft) => query({ op: 'pick', rep: 'solid', origin, direction }, draft).evidence.hit;
console.log('Vessel directory', work);
writeFileSync(source, execFileSync(process.execPath, [fileURLToPath(new URL('points.mjs', import.meta.url))],
  { maxBuffer: 32 * 1024 * 1024 }));
const ray = (origin, direction, expect) => ({ kind: 'ray', rep: 'solid', origin, direction, expect });
const expectHit = (patch, rgb) => ({ kind: 'hit', target: { part: 'cup', patch }, rgb });
writeFileSync(policy, JSON.stringify({ visual_review: true, rules: {
  handle: ray([21,-40,19], [0,1,0], { kind: 'clear' }),
  mouth: ray([0,0,45], [0,0,-1], expectHit('base')),
  lining: ray([0,0,16], [0,-1,0], expectHit('walls', [240,217,178])),
} }));
run('entity', 'build', source, '--checks', policy, '--out', project);

const hit = pick([0, -40, 15.75], [0, 1, 0]);
const { part, patch, point_id: seed } = hit;
assert.match(seed, /^outer\./);
const radius = 6;
const selection = query({ op: 'neighborhood', rep: 'solid', target: { part, patch }, seed, radius });
const samples = selection.evidence.points;
const ids = Object.keys(samples);
assert(ids.length > 100 && ids.every(key => key.startsWith('outer.')));
// Draw an eight-ray sun with the actual picked point as its origin.
const [cx, , cz] = samples[seed].pos;
const rays = ids.filter(key => {
  const [x, , z] = samples[key].pos;
  const d = Math.hypot(x - cx, z - cz);
  const tip = 2.6 + 2.4 * Math.max(0, Math.cos(8 * Math.atan2(z - cz, x - cx))) ** 2;
  return d <= 1.5 || (d >= 2.1 && d <= tip);
});
const sculpt = (tool, radius) => ({ op: 'sculpt', part, patch, seed, radius, tool });
writeFileSync(trial, JSON.stringify({
  mode: 'trial', operation_id: id, base_revision: selection.revision, changes: [{ rep: 'solid', ops: [
    sculpt({ kind: 'pull', distance: 0.45 }, radius),
    sculpt({ kind: 'smooth', strength: 0.5 }, radius),
    { op: 'draw', part, patch, stroke: { id: 'sun', region: { kind: 'points', ids: rays },
      effect: { kind: 'paint', material: { rgb: [255, 186, 74], metallic: 0.32, roughness: 0.33 } } } },
    sculpt({ kind: 'refine', spacing: 0.4, prefix: 'detail' }, radius),
  ] }],
}, null, 2));
const result = JSON.parse(run('entity', 'edit', project, '--request', trial));
assert.equal(result.entry.state, 'draft');
assert(result.entry.eligible);
assert.equal(result.active_revision, selection.revision);
const inner = seed.replace('outer.', 'inner.');
const readPoint = (point_id, draft) =>
  query({ op: 'source', rep: 'solid', part, patch, point_id }, draft).evidence.source.data;
assert.deepEqual(readPoint(inner, id), readPoint(inner));
assert.deepEqual(readPoint(seed, id).material.rgb, [255, 186, 74]);
assert.equal(pick([21, -40, 19], [0, 1, 0], id), null);
assert.equal(pick([0, 0, 45], [0, 0, -1], id).patch, 'base');
assert.match(pick([0, 0, 16], [0, -1, 0], id).point_id, /^inner\./);
for (const draft of [undefined, id]) {
  const rep = query({ op: 'artifacts' }, draft).build.representations.solid;
  const scene = join(project, rep.vxc_path);
  run('check', scene);
  run('check', join(project, rep.asset.pack_path));
  if (render) run('render-qa', scene, '--out', join(work, draft || 'before'),
    '--width', '768', '--height', '720', '--upscale', '1', '--gif-frames', '0', '--diag-views');
}
console.log({ seed, selected: ids.length, painted: rays.length, revision: result.entry.candidate_revision });
