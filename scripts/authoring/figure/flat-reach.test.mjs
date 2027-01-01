import assert from 'node:assert/strict';
import { test } from 'node:test';
import { reach, reachTask, pairedSpans, checkReach } from '../../../skills/voxlet-craft/scripts/figure/flat/reach.mjs';
import { goal, predict } from '../../../skills/voxlet-craft/scripts/figure/flat/plan.mjs';
import { solve } from '../../../skills/voxlet-craft/scripts/figure/flat/index.mjs';

// Anonymous full-body measurements. The center span narrows toward the
// jaw, with a pair of raised, detached side spans before the sleeves join.
const m = {
  crown: 60, sole: 460, chin: [210,330], eyes: [[170,210],[250,210]], eye_gap: 80,
  layers: [{}], canvas: [420,520], reasons: [], sections: [],
  evidence: { feet: { source: 'outer', separation_y: 425, centers: [[190,460],[230,460]], widths: [22,22] } },
  detail: { rows: Array.from({length:24}, (_,i) => ({ y: 333+5.3*i, radius: .20,
    corners: i < 4 || i > 20 ? 4 : .10 })) },
};
const g = goal(m,2.3);
function spans(r = 96, center = 210, jaw = 330) {
  return Array.from({length:16}, (_,i) => ({
    y: jaw-12+i, spans_at_min: [[center-r, center-65], [center-58+i, center+58-i], [center+65, center+r]],
  }));
}
const ink = rows => ({ mask_consumers: [], source: { rows } });
const io = { profile: () => ink(spans()) };

test('only clipped reductions with observed bilateral support enter the larger step', () => {
  const far = reach(io,m,g);
  assert.ok(g.clipped && far.goal.achieved < g.achieved);
  assert.equal(far.goal.step_heads, 2.3);
  for (const heads of [1.4,1.5,1.65]) assert.equal(reach({},m,goal(m,heads)),null);
  assert.equal(reach({ profile: () => ({ ...ink(spans()), mask: 'other' }) },m,g),null);
  assert.equal(reach(io,{ ...m, layers:[{},{}] },g),null);
  assert.equal(pairedSpans(spans().map(r => ({ ...r, spans_at_min:r.spans_at_min.slice(1) })),g),null);
  assert.equal(pairedSpans(spans().slice(-3),g),null);
});

test('joined mesh stays oriented between the source and destination, including seams', () => {
  const far = reach(io,m,g);
  // Supply ordered section samples; the CLI integration checks the real
  // interpolation and continuously swept contact test.
  const scale = far.p.height/g.h;
  const view = { evaluate({input}) {
    const stop = g.base-g.foot;
    return { landmarks: input.landmarks.map(({id,point:[,y]}) => {
      const t = Math.max(0,Math.min(1,(y-g.jaw)/(stop-g.jaw)));
      return { id, to: [scale+(1-scale)*t,
        y < g.jaw ? g.top+(y-g.top)*scale : y-(g.h-far.p.height)*(1-t)] };
    }) };
  } };
  const task = reachTask(view,m,far.goal,far.p);
  const { positions, handles, triangles, require_linear_orientation, linear_contact } = task.input;
  assert.equal(require_linear_orientation,true);
  assert.equal(linear_contact,'report');
  for (const t of [0,.25,.5,.75,1]) {
    const points = handles.map(({vertex:i,target}) => target.map((v,j) => v*t+positions[i][j]*(1-t)));
    for (const [a,b,c] of triangles) {
      const [[x,y],[u,v],[p,q]] = [points[a],points[b],points[c]];
      assert.ok((u-x)*(q-y)-(p-x)*(v-y) > 0);
    }
  }
  const collision = { evaluate: () => ({ linear_contact: { status: 'possible_contact' } }) };
  assert.equal(predict(collision,m,far.goal,far.p,task),null);
});

test('lost arm separation or altered bottom coverage vetoes an otherwise confident draft', () => {
  const far = reach(io,m,g);
  const check = (ups,shoe) => {
    const draft = {}, view = { base: {}, profile(state,part,[,y]) {
      if (y < 400) return ink(ups);
      return ink([{spans_at_min: [[100,state === draft ? shoe : 140]]}]);
    } };
    const result = { p:far.p, geometry:{terms:{distortion:.4,shear:.1}},
      score:{ loss:.08, reasons:[], terms:{ height:0, pins:0, face:0, gap:0 } } };
    checkReach(view,draft,far.goal,result);
    return result.score.loss;
  };
  const arms = spans(76,210,234);
  assert.equal(check(arms,140),.08);
  assert.equal(check([],140),null);
  assert.equal(check(arms,139),null);
});

test('failed swept check keeps the failed attempt and restores the limited control step', async () => {
  let checked = false;
  const engine = {
    ...io,
    evaluate({kind,input}) {
      if (kind === 'warp') {
        checked = true;
        return { linear_contact: { status: 'budget_exhausted' } };
      }
      return { landmarks: input.landmarks.map(({id,point}) => ({
        id, to: id.startsWith('slice') ? [.7, point[1]] : point,
      })) };
    },
    draft(id, [task]) {
      assert.equal(task.kind,'form');
      return { id, file: id, revision:'rev-'+id };
    },
    prove() { return {checked:true}; },
  };
  const scale = g.achieved/g.h;
  const observed = { ...m, chin:[210,60+g.achieved], eye_gap:80*scale,
    eyes:m.eyes.map(([x,y]) => [210+(x-210)*scale,60+(y-60)*scale]) };
  const result = await solve(engine, () => observed, m, 2.3);
  assert.ok(checked);
  assert.equal(result.attempts[0].rejected,'unverified_mesh');
  assert.equal(result.goal.achieved,g.achieved);
  assert.equal(result.attempts.find(a => a.id === 'direct').p.height,g.achieved);
  assert.equal(result.direct_best,'direct');
  assert.ok(result.shaped_best);
  assert.notEqual(result.shaped_best,'extended');
  assert.equal(result.review_required,false);
});
