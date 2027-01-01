import assert from 'node:assert/strict';
import test from 'node:test';
import { coverageLoss, evaluate, outcome, recognition, summarize } from './evaluate-flat.mjs';

const ref = { id: 'sample', artist: 'a', split: 'dev', crownY: 10, chinY: 50, soleY: 110, eyes: [[30, 34], [50, 34]] };
const near = (a, b) => assert.ok(Math.abs(a-b) < 1e-10, 'Expected ' + a + ' near ' + b);

test('recognition uses original centers and independently annotated height', () => {
  const measured = { crown: 17, chin: [47, 62], sole: 127, eyes: [[40, 45], [57, 41]] };
  const result = recognition(ref, measured, 7, 2);
  near(result.eyePx, 2.5);
  near(result.eyeH, .025);
  near(result.chinH, .05);
  near(result.fractionError, 45/110-.4);
  near(result.fixedError, .10);
  const cropped = recognition({ ...ref, soleY: null }, measured, 7, 2);
  assert.equal(cropped.eyePx, 2.5);
  for (const k of ['chinH', 'eyeH', 'fractionError', 'fixedError']) assert.equal(cropped[k], null);
  assert.equal(recognition(ref, { eyes: [null, [2, 4]] }, 0, 2).eyePx, null);
});

test('achieved shape similarity does not imply the requested target was reached', () => {
  const moved = { ...ref, chinY: 60, eyes: [[27.5, 40], [52.5, 40]] };
  const exact = outcome(ref, moved, 2, 2);
  for (const [key, value] of Object.entries(exact)) assert.equal(value, key === 'heads' ? 2 : 0);
  const clipped = outcome(ref, moved, 2.5, 2);
  near(clipped.target, .1);
  assert.equal(clipped.step, 0);
  assert.equal(clipped.face, 0);
  near(clipped.eyeGap, .05);
  const stretch = outcome(ref, { ...moved, eyes: [[30, 40], [50, 40]] }, 2, 2);
  near(stretch.face, .025);
  near(stretch.shapeGap, .05);
  assert.equal(stretch.target, 0);
  const partial = outcome({ ...ref, eyes: null }, { ...moved, eyes: null }, 2, 2);
  assert.equal(partial.eyes, undefined);
  assert.equal(partial.target, 0);
});

test('bottom coverage uses complete row spans, including disconnected shoes', () => {
  const a = new Map([[10, [[0, 2], [4, 6]]], [11, []]]);
  const b = new Map([[10, [[1, 5]]], [11, [[0, 1]]]]);
  near(coverageLoss(a, b), 1-2/7);
  assert.equal(coverageLoss(a, a), 0);
  assert.equal(coverageLoss(a, new Map([[10, []], [11, []]])), 1);
  assert.equal(coverageLoss(new Map([[10, []]]), new Map([[10, []]])), null);
});

test('a missing run remains in the selected split without inventing baseline pairs', () => {
  const labels = [ref, { ...ref, split: 'other' }];
  const report = evaluate('unused', labels, import.meta.filename, 'dev');
  assert.equal(report.all.n, 1);
  assert.equal(report.all.statuses.missing, 1);
  assert.equal(report.all.recognition.chinH.missed, 1);
  assert.equal(report.all.recognition.chinH.fixedPaired.n, 0);
  assert.equal(report.all.recognition.chinH.p90, null);
  assert.throws(() => evaluate('unused', [ref, ref], '.', 'dev'), /duplicate/);
  assert.throws(() => evaluate('unused', labels, '.', 'absent'), /Empty/);
  assert.throws(() => evaluate('unused', labels, '.', 'dev', NaN), /head count/);
  assert.throws(() => evaluate('unused', [{ ...ref, id: '../bad' }], '.', 'dev'));
});

test('the comparison never fills a missing shaped candidate with a fallback', () => {
  const base = { status: 'draft', artist: 'a', reasons: [], readback: [{ warnings: [] }],
    missing: [], recognition: { fixedError: .1 }, ratio: .4, H: 100 };
  const draft = target => ({ errors: { target }, support: {} });
  const rows = [
    { ...base, direct: draft(.03), chosen: draft(.03), directBest: draft(.03), winner: 'direct' },
    { ...base, direct: draft(.04), chosen: draft(.03), directBest: draft(.029), shapedBest: draft(.03) },
    { ...base, direct: draft(.06), chosen: draft(.02), shapedBest: draft(.02) },
    { ...base, status: 'abstained', direct: draft(.07) },
  ];
  const { directToChosen: any, directBestToShapedBest: strict } = summarize(rows);
  assert.equal(any.target.improvedOverHalfPx, 2);
  assert.equal(any.target.tied, 1);
  assert.equal(any.target.direct.n, 3);
  near(any.target.direct.p90, .056);
  assert.deepEqual(strict.pairing, { attemptedWithReference: 4, n: 1, fromOnly: 1, toOnly: 1, neither: 1 });
  assert.equal(strict.target.worse, 1);
  assert.equal(strict.target.worseOverHalfPx, 0);
  assert.equal(strict.eyes.shapedBest.n, 0);
});
