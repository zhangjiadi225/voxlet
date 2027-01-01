import assert from 'node:assert/strict';
import { test } from 'node:test';
import { solve } from '../../../skills/voxlet-craft/scripts/figure/flat/index.mjs';
import { goal, design, score } from '../../../skills/voxlet-craft/scripts/figure/flat/plan.mjs';
import { bodyBands, distribute, probeBands, risks } from '../../../skills/voxlet-craft/scripts/figure/flat/strain.mjs';
import { rejection } from '../../../skills/voxlet-craft/scripts/figure/flat/rejection.mjs';

const near = (a,b) => assert.ok(Math.abs(a-b) < 1e-10, 'Expected ' + a + ' near ' + b);
const measurement = {
  crown: 3, sole: 103, chin: [50,53], eyes: [[40,32],[60,32]], eye_gap: 20, reasons: [],
  sections: [{ y: 65, span: [22,78] }],
  evidence: { feet: { separation_y: 91, centers: [[42,103],[58,103]], widths: [8,8] } },
  detail: { outer_area: [.007,.04], rows: Array.from({length: 24}, (_,i) =>
    ({ y: 54+i*2, radius: .25, corners: i > 4 && i < 10 ? 9 : 1 })) },
};

test('length redistribution conserves total height and respects per-strip limits', () => {
  for (const mean of [-.45, -.35, -.11, 0, .06, .4, .45]) {
    const strain = distribute([1, 5, 12, 2], [.05, .1, .1, 0], mean);
    near(strain.reduce((a,b) => a+b)/strain.length, mean);
    assert.ok(strain.every(v => Math.abs(v) <= .45));
  }
  const [a,b,c] = distribute([1,12,1], [0,0,0], .18);
  near(a,c);
  near(a,12*b);
  assert.throws(() => distribute([1], [], 0));
  assert.throws(() => distribute([1], [0], .5));
  assert.throws(() => distribute([0], [0], .2));
});

test('the eye band stays uniform and the heel is fixed through growth and shrinkage', () => {
  for (const heads of [1.55, 2.3, 5]) {
    const g = goal(measurement,heads);
    const plan = design(g,{height:g.achieved, margin:.025, neck:.38, stiffness:4, fade:1.75},
      bodyBands(measurement,g)).input;
    const pins = plan.stations.map(s => ({ ...s, to: s.to ?? s.at }));
    const lower = pins.find(s => s.id === 'lower_face');
    const jaw = pins.find(s => s.id === 'chin');
    assert.ok(lower.at > measurement.eyes[0][1]+.5);
    near(lower.scale[0], g.achieved/g.h);
    near((lower.to-g.top)/(lower.at-g.top), lower.scale[0]);
    near(jaw.to-g.top,g.achieved);
    assert.ok(pins.every((p,i) => !i || (p.at>pins[i-1].at && p.to>pins[i-1].to)));
    assert.equal(pins.at(-1).rigid_from_previous,true);
    near(pins.at(-2).to,g.base-g.foot);
    near(pins.at(-1).to,g.base);
  }
  assert.deepEqual(risks(measurement), ['asymmetric_outer_ink']);
  assert.deepEqual(risks({}), []);
  assert.deepEqual(bodyBands({},goal(measurement,2.3)), []);
});

test('local shape probes ignore pure similarity and report shear or anisotropy', () => {
  const marks = [];
  const g = goal(measurement,2.3);
  const measure = probeBands(bodyBands(measurement,g),g,marks);
  const map = (a,b,c) => measure(marks.map(({point:[x,y]}) => [a*x+b*(y-78),c*y+21]));
  near(map(1.25,0,1.25).distortion, 0);
  near(map(1,0,2).distortion, 1/Math.sqrt(2));
  near(map(1,.35,1).shear, .35);
  assert.throws(() => map(1,0,-1), /Unordered/);
});

const rasterError = text => Object.assign(Error('command failed'), { stderr: Buffer.from('error: '+text) });
function engine(reject) {
  return {
    evaluate({input}) { return { landmarks: input.landmarks.map(({id,point}) => ({id,to:point})) }; },
    draft(id) {
      const error = reject(id);
      if (error) throw error;
      return { id, file: id, revision: 'revision-'+id };
    },
    prove(id,draft) { assert.equal(draft.id,id); return { checked:true }; },
  };
}
function remeasure() {
  const scale = 2/2.3;
  return { ...measurement, detail: undefined, chin: [50, 3+50*scale],
    eyes: measurement.eyes.map(([x,y]) => [50+(x-50)*scale, 3+(y-3)*scale]), eye_gap: 20*scale };
}

test('recoverable raster rejection stays in the denominator and does not poison later drafts', async () => {
  const first = await solve(engine(id => id === 'direct' && rasterError('shape task 0 would make no change')),
    remeasure,measurement,2.3);
  assert.equal(first.attempts[0].rejected, 'unchanged_pixels');
  assert.equal(first.direct_best,null);
  assert.ok(first.shaped_best);
  assert.equal(first.shaped_best,first.winner);
  const fail = rasterError('form would clip occupied source row 31 at the canvas edge');
  const later = await solve(engine(id => id !== 'direct' && fail),remeasure,measurement,2.3);
  assert.equal(later.winner,'direct');
  assert.equal(later.shaped_best,null);
  assert.equal(later.attempts[1].rejected,'clipped_pixels');
  const all = await solve(engine(() => fail),remeasure,measurement,2.3);
  assert.equal(all.status,'abstained');
  assert.ok(all.attempts.every(a => a.score.loss === null));
  assert.equal(rejection(rasterError('form removes every occupied source pixel')), 'empty_drawing');
  assert.equal(rejection(rasterError('warp raster workspace exceeds byte budget')), 'warp_budget');
  assert.equal(rejection(rasterError('warp raster work exceeds budget, use smaller local patches')), 'warp_budget');
});

test('revision, integrity and I/O errors stop all branches', async () => {
  for (const error of [rasterError('stale source revision'), Error('ineligible'), Error('I/O failure')]) {
    await assert.rejects(solve(engine(() => error),remeasure,measurement,2.3), e => e === error);
  }
});

test('tracking a weaker face requires two original pupils, a dark chin stroke and subpixel agreement', () => {
  const original = structuredClone(measurement);
  Object.assign(original.evidence, { eyes:{ spread:null }, detector:[0,0,0,0,.52],
    chin:{ stroke_y:53, edge_strength:.71 }, eye_source:'pupils' });
  const subject = structuredClone(original);
  subject.reasons = ['weak_face_evidence'];
  subject.evidence.detector[4] = .14;
  const g = goal(original,2);
  const inspect = () => score(original,g,{ loss:0 },subject);
  assert.equal(inspect().loss,0);
  subject.eyes[0][0] -= 2;
  assert.deepEqual(inspect().reasons,['weak_tracking']);
  subject.eyes[0][0] += 2;
  delete subject.evidence.chin.stroke_y;
  assert.equal(inspect().loss,null);
  subject.evidence.chin.stroke_y = 53;
  subject.reasons.push('unverified_feet');
  assert.equal(inspect().loss,null);
  assert.deepEqual(risks({ evidence:{ feet:{ source:'staggered' } } }),['inspect_foot_support']);
});
