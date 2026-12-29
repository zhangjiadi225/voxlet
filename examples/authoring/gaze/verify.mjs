// Exercise the actual action mapper and compiled pixel ownership tables.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { openSession, read } from '../inspector/session.mjs';

if (process.argv.length > 4) throw new Error('Use verify.mjs [voxlet] [output-parent]');
const { work, cli, run, save } = openSession('gaze-verify');
const root = fileURLToPath(new URL('.', import.meta.url));
const donor = join(root, 'pebble.json');
const target = read(join(root, 'lantern.json'));
const policy = read(join(root, 'checks.json'));
const action = 'gaze_sweep';
const layer = (doc, part) => doc.representations.front.layers.find(l => l.part === part);
const project = join(work, 'lantern');
const { pattern } = cli(donor, { op: 'action', action }).evidence;
const { revision } = cli(project, { mode: 'create', source: target, policy });
const proposal = path => cli(path, { op: 'action', action, pattern }).evidence;
const plan = proposal(project);
assert.equal(plan.can_confirm, true, plan.reason);
assert.deepEqual(plan.binding, { dot: 'iris', shutter: 'lid' });
assert.deepEqual(plan.conflicts, []);
const draft = 'gaze-transfer';
const trial = cli(project, {
  mode: 'trial', operation_id: draft, base_revision: revision, changes: plan.changes,
});
assert.equal(trial.stop, 'passed');
assert.equal(trial.entry.eligible, true);
assert.equal(trial.entry.candidate_revision, plan.candidate_revision);

function frames(path, clip, operation) {
  const { build } = cli(path, { op: 'artifacts' }, operation);
  const { asset, vxc_path } = build.representations.front;
  for (const file of [asset.pack_path, vxc_path]) run(['check', join(path, file)]);
  return read(join(path, asset.locations_path)).frames.filter(f => f.action === clip);
}

const directions = ['center', 'left', 'up_left', 'up', 'up_right', 'right', 'down_right', 'down', 'down_left'];
const lids = ['open', 'half', 'closed'];
const apertureByBeat = [0, 0, 0, 1, 1, 0, 0, 1, 0, 1, 2, 0];
const sweep = [...directions, 'center', 'center', 'center'].map((dir, i) => [dir, apertureByBeat[i]]);
assert.equal(pattern.looped, true);
assert.deepEqual(pattern.tracks.dot.poses, sweep.map(([dir]) => 'gaze_' + dir));
assert.deepEqual(pattern.tracks.shutter.poses, sweep.map(([, lid]) => 'lid_' + lids[lid]));
const grid = lids.flatMap((_, lid) => directions.map(dir => [dir, lid]));

// These extra states are test inputs, independently compiled by Voxlet.
function combinations(name, source, pupil, lid) {
  const path = join(work, name);
  const doc = structuredClone(source);
  doc.actions.grid = { beats_ms: grid.map((_, i) => i * 120) };
  const eye = layer(doc, pupil);
  const shutter = layer(doc, lid);
  (eye.keys ??= {}).grid = grid.map(([dir]) => eye.poses['gaze_' + dir]);
  (shutter.keys ??= {}).grid = grid.map(([, i]) => shutter.poses['lid_' + lids[i]]);
  cli(path, { mode: 'create', source: doc });
  return frames(path, 'grid');
}

function check(samples, states, pupil, white, lid, dx) {
  assert.equal(samples.length, states.length);
  if (states === sweep) assert.equal(samples[0].image_id, samples.at(-1).image_id);
  for (const [i, { beat, time_ms, parts }] of samples.entries()) {
    const [dir, aperture] = states[i];
    const eye = parts[pupil], socket = parts[white], shutter = parts[lid];
    const label = [pupil, beat, dir, lids[aperture]].join(' ');
    assert.deepEqual([beat, time_ms, shutter.source_frame], [i, i * 120, aperture], label);
    const sign = (positive, negative) => Number(dir.includes(positive)) - Number(dir.includes(negative));
    const delta = eye.anchors.center.map((v, axis) => v - socket.anchors.center[axis]);
    assert.deepEqual(delta, [dx * sign('right', 'left'), sign('down', 'up')], label);
    assert.ok(Object.values(parts).every(p => !p.clipped && p.projected > 0), label);
    // Opaque eyes with open lids must fit entirely on the white. Its lost
    // coverage equals the pupil area, even at the four extreme diagonals.
    const visible = eye.visible + socket.visible;
    if (aperture === 0) {
      assert.equal(eye.visible, eye.projected, label);
      assert.equal(visible, socket.projected, label);
    } else if (aperture === 1) {
      assert.ok(eye.visible > 0 && visible < socket.projected, label);
    } else {
      assert.equal(visible, 0, label);
      assert.deepEqual(eye.occluded_by, [lid], label);
    }
  }
}

const pebble = read(donor);
const original = join(work, 'pebble');
cli(original, { mode: 'create', source: pebble });
check(frames(original, action), sweep, 'dot', 'window', 'shutter', 1);
check(frames(project, action, draft), sweep, 'iris', 'sclera', 'lid', 2);
check(combinations('small', pebble, 'dot', 'shutter'), grid, 'dot', 'window', 'shutter', 1);
check(combinations('wide', target, 'iris', 'lid'), grid, 'iris', 'sclera', 'lid', 2);

const missing = structuredClone(target);
delete layer(missing, 'lid').poses.lid_half;
const incomplete = join(work, 'missing-pose');
cli(incomplete, { mode: 'create', source: missing, policy });
const refused = proposal(incomplete);
assert.equal(refused.can_confirm, false);
assert.ok(refused.conflicts.some(c => c.kind === 'missing_pose' && c.pose === 'lid_half'));
const broken = structuredClone(target);
layer(broken, 'lid').frames.pop();
assert.throws(() => cli(join(work, 'missing-frame'), { mode: 'create', source: broken }),
  error => /lid: invalid named pose lid_closed/.test(error.stderr));

// Probe eye overflow and canvas clipping separately. The compiler accepts
// an off-centre pupil, so the example must inspect ownership at that beat.
const drift = structuredClone(target);
const poses = layer(drift, 'iris').poses;
poses.gaze_left.shift = [-3, 0];
poses.gaze_right.shift = [40, 0];
const edge = combinations('drift', drift, 'iris', 'lid');
const { iris, sclera } = edge[directions.indexOf('left')].parts;
assert.equal(iris.clipped, 0);
const overflow = iris.visible + sclera.visible - sclera.projected;
assert.equal(overflow, 6);
const clipped = edge[directions.indexOf('right')].parts.iris.clipped;
assert.equal(clipped, 18);

const report = {
  donor: pebble.entity_id, target: target.entity_id, binding: plan.binding,
  candidate_revision: plan.candidate_revision, beats_per_actor: sweep.length,
  combinations_per_actor: grid.length, missing_pose_refused: true, missing_frame_refused: true,
  negative_cases: { outside_eye: overflow, outside_canvas: clipped },
};
save('report.json', report);
console.log(report);
