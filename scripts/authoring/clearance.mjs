// Transfer first, then reload the draft into two independent projects.
// Only the wheel assembly moves between the two cases.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { openSession, read, root } from '../../examples/authoring/inspector/session.mjs';

const { work, mcp, cli, save, qa, render } = openSession('clearance');
execFileSync(process.execPath, [join(root, 'transfer.mjs'), process.argv[2] ?? 'voxlet', work,
  ...(render ? ['--render'] : [])], { stdio: 'inherit' });
const source = resolve(work, readdirSync(work).find(name => name.startsWith('transfer-')));
const { candidate } = read(join(source, 'result.json'));
const { origin, traces } = read(join(source, 'contacts.json'));
const target = join(source, 'target');
const original = read(join(target, 'sources', candidate + '.json'));
const { policy } = read(join(target, 'entity-build.json')).repository;
const originalRules = Object.keys(policy.rules);
const action = 'wave.r';
const fingers = traces.map(t => t.marker.part);
assert.equal(fingers.length, 2);
const probes = {};
const expect = { playing: { kind: 'clip', actor: 'unit', action } };
for (const [i, part] of fingers.entries()) {
  const direction = [i ? -1 : 1, 0, 0];
  const target = { part, patch: traces[i].marker.particle.patch };
  const id = 'opening.' + part;
  probes[id] = { kind: 'ray', origin, direction };
  expect[id] = { kind: 'hit', actor: 'unit', ...target };
  policy.rules[id] = {
    kind: 'posed_ray', rep: 'solid', action, beat: 0, origin, direction, detail: 'full',
    expect: { kind: 'hit', target },
  };
}
for (const beat of [3, 7]) {
  policy.rules['visible-contact.' + beat] = {
    kind: 'pixel_contact', rep: 'front', first: fingers[0], second: fingers[1], action, beat,
  };
}

function create(directory, doc) {
  return mcp(join(work, directory), { mode: 'create', source: doc, policy }).revision;
}
function move(directory, revision, restore) {
  const project = join(work, directory);
  const patches = [['wheel.r', 'rim'], ['wheel.r', 'trim'], ['shaft.r', 'pin']];
  // Move the rim and axle outwards and up together. This keeps the axle
  // away from the suspension while crossing the gap between the pads.
  // Float translations need not round-trip (e.g. the 0.4 unit axle offset).
  // Restore the exact three patches from the pinned pre-edit revision.
  const ops = patches.flatMap(([part, patch]) => restore ? [
    { part, patch, op: 'remove_patch' },
    { part, patch, op: 'add_patch', source: original.representations.solid.nodes[part].patches[patch] },
  ] : [{ part, patch, op: 'move_patch', delta: [-9, 0, 4] }]);
  const result = mcp(project, {
    mode: 'trial', base_revision: revision, operation_id: 'wheel', changes: [{ rep: 'solid', ops }],
  });
  const report = cli(project, { op: 'trial', operation_id: 'wheel' });
  assert.equal(report.eligible, result.entry.eligible);
  save(directory + '-trial.json', report);
  return report;
}
function compose(directory, revision, error) {
  const output = 'scene-' + directory;
  mcp(work, { mode: 'compose', output, cast: {
    id: output, assets: { shared: { directory, revision, rep: 'solid' } },
    actors: { unit: { asset: 'shared', action } },
    acceptance: { times_ms: [0], probes, expect, detail: 'full' },
  } }, undefined, error);
  assert.equal(existsSync(join(work, output)), !error);
  if (!error) {
    const check = cli(join(work, output), { op: 'scene' });
    assert.equal(check.acceptance.passed, true);
    qa(join(work, output, 'scene.vxc'), output, []);
  }
}

assert.equal(create('clear', original), candidate);
const blocked = move('clear', candidate, false);
assert.equal(blocked.eligible, false);
const checks = blocked.after.checks;
for (const name of originalRules) assert.equal(checks[name].status, 'pass', name);
const failed = Object.keys(checks).filter(key => checks[key].status !== 'pass');
assert.deepEqual(failed, ['opening.digit.inner']);
const hit = checks[failed[0]].evidence.hit;
assert.equal(hit.part, 'wheel.r');
assert.equal(hit.patch, 'rim');
const clear = join(work, 'clear');
mcp(clear, {
  mode: 'accept', operation_id: 'wheel', base_revision: candidate, candidate_revision: blocked.after.revision,
}, undefined, /did not meet/);
assert.equal(cli(clear, { op: 'history' }).active_revision, candidate);
const obstructed = read(join(clear, 'sources', blocked.after.revision + '.json'));
assert.equal(create('blocked', obstructed), blocked.after.revision);
compose('blocked', blocked.after.revision, /scene acceptance/);
compose('clear', candidate);

const restored = move('blocked', blocked.after.revision, true);
assert.equal(restored.eligible, true);
assert.equal(restored.after.revision, candidate);
assert.deepEqual(Object.keys(restored.after.checks), Object.keys(checks));
for (const check of Object.values(restored.after.checks)) assert.equal(check.status, 'pass');
assert.equal(policy.visual_review, true);
const summary = {
  candidate, collision: blocked.after.revision, failed, hit,
  retainedChecks: originalRules.length, restoredChecks: Object.keys(restored.after.checks).length,
  requiresVisualReview: policy.visual_review,
};
save('result.json', summary);
console.log(JSON.stringify(summary));
