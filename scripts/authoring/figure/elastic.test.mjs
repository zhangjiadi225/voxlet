import assert from 'node:assert/strict';
import { test } from 'node:test';
import { relax } from '../../../skills/voxlet-craft/scripts/figure/flat/conformal.mjs';
import { elasticTask, extension } from '../../../skills/voxlet-craft/scripts/figure/flat/elastic.mjs';
import { goal } from '../../../skills/voxlet-craft/scripts/figure/flat/plan.mjs';

const grid = (paint) => Array.from({ length: 20 }, (_, y) =>
  Array.from({ length: 40 }, (_, x) => paint(x, y)));
const m = {
  crown: 60, sole: 460, chin: [210,304], eyes: [[170,210],[250,210]], eye_gap: 80,
  layers: [{}], canvas: [420,520], reasons: [], sections: [],
  evidence: { foreground: 'alpha', feet: { source: 'outer', separation_y: 425 } },
  detail: { grid: { bounds: [0,304,420,156], cells: [
    grid(x => x >= 10 && x < 30 ? 1 : 0),
    grid((x,y) => y > 3 && y < 7 && x > 21 && x < 25 ? 1 : 0),
  ] } },
};

test('a rigid translation of a pinned rim translates an unconstrained interior point', () => {
  const positions = [[0,0],[2,0],[2,2],[0,2],[1,1]];
  const triangles = [[0,1,4],[1,2,4],[2,3,4],[3,0,4]];
  const handles = positions.slice(0,4).map(([x,y], vertex) => ({ vertex, target: [x+1,y+2] }));
  const stiffness = triangles.map(() => ({ priority: .8, coverage: 1 }));
  const target = relax({ positions, triangles, handles }, stiffness, 4, 0);
  assert.ok(Math.hypot(target[4].target[0]-2, target[4].target[1]-3) < 1e-6);
});

test('field eligibility requires measured detail, room, one visible layer and legible eyes', () => {
  const g = goal(m, 2.3);
  assert.ok(extension(m, g));
  for (const fields of [{ layers: [{},{}] }, { detail: {} }, { eye_gap: 12 }, { evidence: { foreground: 'flat_border' } }])
    assert.equal(extension({ ...m, ...fields }, g), null);
  for (const patch of [{ clipped: false }, { foot: 2 }, { requested: g.achieved }])
    assert.equal(extension(m, { ...g, ...patch }), null);
});

test('a lateral detail affects free vertices while the face scales uniformly and the shoe band stays put', () => {
  const { goal: g, p } = extension(m, goal(m, 2.3));
  const { input } = elasticTask(m, g, p);
  const { input: plain } = elasticTask(m, g, { ...p, stiffness: 0 });
  assert.equal(input.linear_contact, 'report');
  assert.equal(input.require_linear_orientation, true);
  assert.equal(input.handles.length, input.positions.length);
  assert.notDeepEqual(input.handles, plain.handles);
  const targets = input.handles.map(h => h.target);
  const area = (a,b,c) => (b[0]-a[0])*(c[1]-a[1]) - (b[1]-a[1])*(c[0]-a[0]);
  assert.ok(input.triangles.every(t => area(...t.map(i => targets[i])) > 0));
  for (const [i,[x,y]] of input.positions.entries()) {
    const [u,v] = targets[i], scale = p.height/g.h;
    if (y <= g.jaw) assert.ok(Math.hypot(u-g.center-scale*(x-g.center), v-g.top-scale*(y-g.top)) < 1e-8);
    if (y >= g.base-g.foot) assert.ok(Math.hypot(u-x,v-y) < 1e-8);
  }
});
