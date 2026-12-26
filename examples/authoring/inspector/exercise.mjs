// Run each operation in a fresh CLI or MCP process. The output folder contains
// the library, two pinned takes, an unapproved repair and machine-readable results.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { performance } from 'node:perf_hooks';
import { openSession, read, root } from './session.mjs';

const { work, render, operations, run, cli, mcp, qa, save } = openSession('inspection');
const library = join(work, 'library');
const project = join(library, 'robot');
const repairs = join(work, 'repair');
const source = read(join(root, 'entity.json'));
const policy = read(join(root, 'checks.json'));
const started = performance.now();

// First session creates the source. The next process only knows the library.
const { build, revision } = mcp(project, { mode: 'create', source, policy });
const find = { op: 'find', filter: {
  tags: ['blue-light'], part: { role: 'gripper', side: 'right' }, actions: ['wave.r'],
  representations: ['front', 'solid'], editable: true,
} };
const found = cli(library, find);
assert.equal(found.matches.length, 1);
assert.equal(found.matches[0].revision, revision);
const picked = join(library, found.matches[0].directory);
const describe = { op: 'describe', selector: find.filter.part };
const info = mcp(picked, describe);
assert.deepEqual(info, cli(picked, describe));
assert.equal(info.evidence.parts['hand.r'].inherited_pivots['wave.r'], 'forearm.r');
const checks = cli(picked, { op: 'checks' }).evidence.checks;
assert(Object.values(checks).every(f => f.status === 'pass'));
const scenes = {};
for (const rep of ['front', 'solid']) {
  const artifact = build.representations[rep];
  run(['check', join(picked, artifact.asset.pack_path)]);
  qa(join(picked, artifact.vxc_path), rep, ['--clip', 'wave.r', ...(rep === 'solid' ? ['--diag-views'] : [])]);
  const motion = checks[rep + '_motion'].evidence;
  assert.equal(motion.cycles, 2);
  const command = read(join(root, 'duet-' + rep + '.json'));
  command.cast.assets.unit.directory = found.matches[0].directory;
  command.cast.assets.unit.revision = revision;
  const take = mcp(library, command);
  const dir = join(library, take.output);
  const request = read(join(root, 'inspect-' + rep + '.json'));
  const result = cli(dir, request);
  assert.deepEqual(result, mcp(dir, request));
  assert.equal(take.selected, 'mira');
  assert.equal(result.selected, take.selected);
  assert.equal(result.samples.length, request.inspection.times_ms.length * request.inspection.views.length);
  for (const sample of result.samples) {
    assert.equal(sample.actors.find(actor => actor.actor === 'echo').clip, '__rest');
    assert.equal(sample.actors.find(actor => actor.actor === take.selected).clip, 'wave.r');
    assert.equal(sample.probes.feet.supported, true);
    if (rep === 'front') assert.equal(sample.probes.light.visible_in_scene, 22);
    else {
      assert.equal(sample.probes.sensor.hit.part, 'body');
      for (const name of ['hand_frame', 'arm_frame', 'hand_head', 'hand_wheel_r', 'hand_wheel_l']) {
        const measurement = sample.probes[name];
        assert.equal(measurement.status, 'pass', name + ' at ' + sample.time_ms + ' ms ' + JSON.stringify(measurement));
      }
    }
  }
  if (rep === 'solid') {
    assert.equal(result.geometry.cards + result.geometry.bricks, 0);
    assert(result.geometry.particles > 0);
  }
  const comparisons = [];
  for (const camera of request.inspection.views) {
    qa(join(dir, 'scene.vxc'), rep + '-' + camera, ['--preset', camera]);
    if (render) {
      const frame = cli(dir, { op: 'scene_render', actor: take.selected, camera, size: [768, 440],
        time_ms: 300, detail: 'full', compare_part: rep === 'solid' ? 'hand.r' : undefined });
      assert(frame.above_one_level_pixels > 0 && frame.max_channel_delta > 1);
      comparisons.push(frame);
    }
  }
  save('scene-' + rep + '.json', result);
  scenes[rep] = { selected: take.selected, geometry: result.geometry, cycles: motion.cycles, comparisons };
}

// Deliberately damage a separate copy. No process mutates the example on disk.
const broken = structuredClone(source);
const hand = broken.representations.front.layers.find(layer => layer.part === 'hand.r');
hand.keys = { 'wave.r': broken.actions['wave.r'].beats_ms.map((_, i) => i === 3 ? { shift: [2, 0] } : {}) };
broken.representations.solid.nodes['shaft.r'].patches.pin.center[0] = 0.8;
broken.actions['wave.r'].angles_deg['forearm.r'][3] = 55;
const base = mcp(repairs, { mode: 'create', source: broken, policy }).revision;
const id = 'fix-1';
const command = { mode: 'repair', operation_id: id, base_revision: base, budget: 8 };
const proposal = mcp(repairs, command);
// The second process reuses the stored trial without building a new generation.
assert.ok(proposal.work);
assert.deepEqual(proposal.trial_work, proposal.work);
assert.deepEqual(cli(repairs, command), { ...proposal, work: null });
const trial = cli(repairs, { op: 'trial', operation_id: id });
assert.deepEqual(trial.work, proposal.trial_work);
assert.deepEqual(Object.keys(trial.before.checks).filter(k => trial.before.checks[k].status === 'fail'),
  ['axle', 'swing', 'wrist']);
assert(trial.eligible && trial.attempts.length <= command.budget);
assert.equal(trial.before.policy_id, trial.after.policy_id);
assert(Object.values(trial.after.checks).every(f => f.status === 'pass'));
const candidate = { mode: 'accept', operation_id: id, base_revision: base, candidate_revision: trial.after.revision };
mcp(repairs, candidate, undefined, /review/i);
assert.equal(cli(repairs, { op: 'history' }).active_revision, base);
save('trial.json', trial);
if (render) {
  const images = cli(repairs, { op: 'render', action: 'wave.r', times_ms: [300],
    size: [640, 520], detail: 'full', compare_part: 'hand.r' }, id);
  save('review.json', images);
  // An actual reviewer must inspect the files and supply their name.
  save('pending.json', { ...candidate, review: images.review });
}

const report = { revision, scenes, attempts: trial.attempts.length, candidate: trial.after.revision,
  active: base, review: render ? 'pending' : 'no images', operations, elapsed_ms: Math.round(performance.now() - started) };
save('result.json', report);
console.log('Both representations passed. The repair is a draft.', join(work, 'result.json'));
