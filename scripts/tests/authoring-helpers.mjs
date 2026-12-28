import assert from 'node:assert/strict';
import test from 'node:test';
import { loft } from '../../skills/voxlet-craft/scripts/loft.mjs';
import { compare, matchCaptures } from '../../skills/voxlet-visual-qa/scripts/compare-frames.mjs';

const strip = {
  closed: false, across: 2, along: 2, pointBudget: 4, landmarks: ['left', 'right'],
  sections: [
    { id: 'foot', points: { left: [0, 0, 0], right: [2, 0, 0] } },
    { id: 'rim', points: { left: [0, 0, 2], right: [2, 0, 2] } },
  ],
};

test('moving measured landmarks preserves addresses, changing topology does not', () => {
  const { points } = loft(strip);
  const keys = Object.keys(points);
  assert.equal(keys.length, 4);
  assert.deepEqual(points[keys[0]].pos, [0.5, 0, 0.5]);
  assert.deepEqual(points[keys[0]].normal, [0, -1, 0]);
  const taller = structuredClone(strip);
  taller.sections[1].points.right[2] += 1;
  assert.deepEqual(Object.keys(loft(taller).points), keys);
  assert.notDeepEqual(loft(taller).points[keys[0]].pos, points[keys[0]].pos);
  assert.ok(Object.keys(loft({ ...strip, across: 1 }).points).every(k => !Object.hasOwn(points, k)));
  assert.throws(() => loft({ ...strip, along: 3 }), /pointBudget/);
  const folded = structuredClone(strip);
  folded.sections[1].points.right[0] = -1;
  assert.throws(() => loft(folded), /degenerate/);
});

test('matched frames isolate a protected edit and ignore invisible RGB', () => {
  const frame = values => ({ width: 3, height: 1, data: Buffer.from(values) });
  const target = frame([20,0,0,255, 10,0,0,255, 0,0,0,0]);
  const original = frame([40,0,0,255, 10,0,0,255, 1,0,0,0]);
  const candidate = frame([20,0,0,255, 13,0,0,255, 255,0,0,0]);
  const mask = frame([0,0,0,255, 0,0,0,0, 0,0,0,0]);
  const { report, map } = compare(target, original, candidate, mask);
  assert.equal(report.outsideMask, 1);
  assert.equal(report.changedPixels, 2);
  assert.ok(report.afterMeanError < report.beforeMeanError);
  assert.deepEqual(report.changedBoundsInclusive, [0, 0, 1, 0]);
  assert.deepEqual([...map], [0,80,0, 0,0,12, 0,0,0]);
  assert.throws(() => compare(target, original, { ...candidate, width: 1, height: 3 }), /canvas/);
  const capture = { actor: 'actor', requested_clip: 'idle', actual_clip: 'idle', time_ms: 500,
    view_rad: [0, 0], target: [0, 0, 0], ortho_height: 40, size: [320, 180], detail: 'full', budget: 3000 };
  matchCaptures(capture, structuredClone(capture));
  assert.throws(() => matchCaptures(capture, { ...capture, target: [1, 0, 0] }), /target/);
});
