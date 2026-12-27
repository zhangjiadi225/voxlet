// Fixed diagnostic after the blind assignment. Each operation reopens
// the project or the saved scene. An actual visual review is still required.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { openSession, read, root } from './session.mjs';

const { work, render, cli, mcp, qa, save, operations } = openSession('preview');
const library = join(work, 'library');
const project = join(library, 'robot');
const source = read(join(root, 'entity.json'));
const policy = read(join(root, 'checks.json'));
const { revision } = cli(project, { mode: 'create', source, policy });
const command = read(join(root, 'duet-solid.json'));
command.cast.assets.unit.revision = revision;
for (const actor of Object.values(command.cast.actors)) actor.action = 'wave.r';
const take = mcp(library, command);
const saved = join(library, take.output);
const actor = take.selected;
assert.equal(actor, 'mira');
const control = 'echo';
const { inspection } = read(join(root, 'inspect-solid.json'));
delete inspection.selection; // Keep markers for both actors, even in the opposite view.
inspection.markers.push({ part: 'upper.r', anchor: 'elbow' });
const query = { op: 'scene', inspection };
const before = cli(saved, query);
assert.equal(before.scene_id, take.scene_id);
assert.equal(before.cast.actors[actor].asset, before.cast.actors[control].asset);

function tryAmplitude(operation_id, degrees) {
  const ops = [700, 900].map((ms, i) => ({
    op: 'update_key', part: 'forearm.r', action: 'wave.r', local: true,
    key: { ms, deg: i ? -degrees : degrees },
  }));
  return mcp(project, { mode: 'trial', operation_id, base_revision: revision,
    changes: [{ rep: 'solid', ops }] });
}
const excessive = tryAmplitude('lost-cycle', 0);
assert.equal(excessive.entry.eligible, false);
const failed = cli(project, { op: 'trial', operation_id: 'lost-cycle' });
assert.equal(failed.after.checks.solid_motion.status, 'fail');
save('rejected.json', failed);

const trial = tryAmplitude('second-wave', 26);
assert.equal(trial.active_revision, revision);
assert.equal(trial.checks_passed, true);
assert.equal(trial.entry.eligible, true);
const { operation_id } = trial;
const { candidate_revision } = trial.entry;
const preview = { scene: take.output, scene_id: take.scene_id, actor, operation_id, candidate_revision };
const after = mcp(library, { ...query, preview });
assert.deepEqual(after, cli(library, { ...query, preview }));
assert.equal(after.published, false);
assert.deepEqual(after.preview, preview);
assert.deepEqual(after.cast.cameras, before.cast.cameras);
assert.notEqual(after.cast.actors[actor].asset, after.cast.actors[control].asset);
assert.equal(after.sources[after.cast.actors[actor].asset].revision, candidate_revision);
assert.equal(after.sources[after.cast.actors[control].asset].revision, revision);
assert.equal(after.samples.length, inspection.views.length * inspection.times_ms.length);
const pose = (sample, id) => sample.actors.find(item => item.actor === id);
const offset = a => a.markers[0].world[0] - a.markers[1].world[0];
const results = [];
for (const camera of inspection.views) {
  const positions = [];
  for (const sample of after.samples.filter(item => item.camera === camera)) {
    const t = sample.time_ms;
    const old = before.samples.find(item => item.camera === camera && item.time_ms === t);
    assert.deepEqual(pose(sample, control), pose(old, control));
    const current = pose(sample, actor);
    const previous = pose(old, actor);
    assert.equal(current.clip, 'wave.r');
    assert.equal(pose(sample, control).clip, 'wave.r');
    if (t <= 600 || t >= 1000 || t === 800) {
      assert.deepEqual(current.markers, previous.markers);
    }
    for (const name of ['hand_frame', 'arm_frame', 'hand_head', 'hand_wheel_r', 'hand_wheel_l']) {
      assert.equal(sample.probes[name].status, 'pass', name + ' at ' + t);
    }
    if (t >= 600 && t <= 1000) positions.push({ t, old: offset(previous), proposed: offset(current) });
  }
  const amplitude = key => {
    const values = positions.map(p => p[key]);
    return Math.max(...values) - Math.min(...values);
  };
  assert(amplitude('proposed') > 0 && amplitude('proposed') < amplitude('old'));
  results.push({ camera, positions });
}
const trace = { op: 'trace', rep: 'front', action: 'wave.r', marker: inspection.markers[0],
  times_ms: inspection.times_ms };
const path = result => result.evidence.samples.map(s => [s.clip, s.progress, s.location]);
assert.deepEqual(path(cli(project, trace)), path(mcp(project, trace, operation_id)));
mcp(library, { ...query, preview: { ...preview, candidate_revision: revision } }, undefined, /candidate_revision/);
assert.deepEqual(cli(saved, query), before);
assert.equal(cli(project, { op: 'history' }).active_revision, revision);

const frames = [];
const needsReview = [];
qa(join(saved, 'scene.vxc'), 'original', ['--preset', 'south']);
if (render) {
  for (const camera of inspection.views) {
    for (const time_ms of [300, 700, 900]) {
      const request = { op: 'scene_render', actor, camera, time_ms, size: [768, 440],
        detail: 'full', compare_part: 'hand.r' };
      const original = cli(saved, request);
      const proposed = mcp(library, { ...request, preview });
      assert.equal(proposed.published, false);
      for (const frame of [original, proposed]) {
        assert.equal(frame.actual_clip, 'wave.r');
        assert.equal(frame.time_ms, time_ms);
        assert.equal(frame.camera, camera);
        if (frame.above_one_level_pixels === 0 || frame.max_channel_delta <= 1) {
          needsReview.push({ camera, time_ms, reason: 'hand visibility inconclusive', image: frame.image });
        }
        if (frame.difference_edges?.length) {
          needsReview.push({ camera, time_ms, reason: 'check hand framing', edges: frame.difference_edges });
        }
      }
      const same = original.image.image_id === proposed.image.image_id;
      if (time_ms === 300 && !same) {
        needsReview.push({ camera, time_ms, reason: 'first-wave pixels differ, check render variation' });
      } else if (time_ms !== 300 && same) {
        needsReview.push({ camera, time_ms, reason: 'no visible change at the second-wave peak' });
      }
      frames.push({ camera, time_ms, original: original.image, proposed: proposed.image });
    }
  }
}
save('before.json', before);
save('after.json', after);
save('result.json', { revision, preview, results, frames, operations, review: 'pending', needsReview,
  original_root: saved, proposed_root: library });
if (needsReview.length) {
  console.warn('Unresolved frame comparisons', needsReview);
  process.exitCode = 1;
}
console.log('Candidate remains pending.', join(work, 'result.json'));
