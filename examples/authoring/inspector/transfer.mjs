// Transfer a wave with two pinches to longer arms and differently ordered
// drawings. The original inspector and both active revisions stay untouched.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { openSession, read, root } from './session.mjs';

const { work, render, operations, run, cli, mcp, qa, save } = openSession('transfer');
const donor = read(join(root, 'entity.json'));
const rename = input => JSON.parse(JSON.stringify(input).replaceAll('forearm.r', 'elbow_joint'));
const target = rename(donor);
const policy = rename(read(join(root, 'checks.json')));
const action = 'wave.r';
const layer = (doc, id) => doc.representations.front.layers.find(l => l.part === id);
const pinches = [3, 7];

// Change the target's proportions and joint binding before giving it a clip.
target.entity_id = 'long_reach';
target.display_name = 'Beacon · long reach';
target.actions = {};
const arm = layer(target, 'elbow_joint');
arm.frames[0].splice(3, 0, arm.frames[0][3]);
arm.anchors.wrist[1] = 8;
layer(target, 'hand.r').offset[1] = 7;
const nodes = target.representations.solid.nodes;
const elbow = nodes.elbow_joint;
elbow.patches.rail.shape.size[2] = 17;
elbow.patches.rail.center[2] = -12.5;
elbow.anchors.wrist[2] = -21;
nodes['hand.r'].offset[2] = -21;
elbow.binding = { kind: 'blend', start: [0, 0, 5], end: [0, 0, -7] };

// Each finger needs an independent pivot to change the gap in 3D. The two
// pixel views have the same pose names but different local drawing indices.
for (const doc of [donor, target]) {
  const source = doc === donor;
  const surface = doc.representations.solid.nodes;
  const patches = surface['hand.r'].patches;
  layer(doc, 'hand.r').frames = [['.nnnn.', 'ndbbdn', '..nn..']];
  for (const sign of [-1, 1]) {
    const side = sign < 0 ? 'outer' : 'inner';
    const part = (source ? 'jaw.' : 'digit.') + side;
    const old = sign < 0 ? 'grip1' : 'grip2';
    const pad = patches[old];
    delete patches[old];
    const [x, y, z] = pad.center;
    pad.center = [0, 0, z + 6];
    doc.parts[part] = { parent: 'hand.r', role: side + '-finger', side: 'right', limits_deg: [-32, 32] };
    surface[part] = { offset: [x, y, -6], axis: [0, 1, 0], patches: { pad },
      anchors: { grip: [-2 * sign, 0, -8.5] } };
    const poses = { open: {}, closed: { frame: source ? 1 : 2, shift: [sign * 0.38, 0] } };
    const orient = rows => sign < 0 ? rows : rows.map(row => [...row].reverse().join(''));
    const frames = [orient(['nw', 'ns', '.n'])];
    if (!source) frames.push(orient(['nd', 'nw', '.s']));
    frames.push(orient(['nw', 'nw', 'sn']));
    const finger = { part, pivot: [1, 0], offset: [sign * 2, 2], anchors: { grip: [1 - sign, 3] }, frames, poses };
    if (source) {
      const clip = doc.actions[action];
      clip.angles_deg[part] = clip.beats_ms.map((_, i) => pinches.includes(i) ? sign * 30 : 0);
      finger.keys = { [action]: clip.beats_ms.map((_, i) => pinches.includes(i) ? poses.closed : poses.open) };
    }
    doc.representations.front.layers.push(finger);
  }
}

const moving = { part: 'digit.inner', anchor: 'grip' };
const reference = { part: 'digit.outer', anchor: 'grip' };
const search = [{ part: moving.part, deltas_deg: [30] }, { part: reference.part, deltas_deg: [-30] }];
for (const rep of ['front', 'solid']) {
  for (const beat of pinches) {
    policy.rules['closed.' + rep + beat] = { rep, kind: 'join', action, beat, moving, reference, tolerance: 0.15, search };
    policy.rules['open.' + rep + (beat + 1)] = { rep, kind: 'separation', action, beat: beat + 1,
      a: moving, b: reference, minimum: rep === 'front' ? 1.9 : 7.9 };
  }
}

save('donor.json', donor);
const project = join(work, 'target');
const { revision } = mcp(project, { mode: 'create', source: target, policy });
const { pattern } = cli(join(work, 'donor.json'), { op: 'action', action }).evidence;
const plan = mcp(project, { op: 'action', action, pattern }).evidence;
assert.equal(plan.status, 'can_generate', plan.reason);
assert.equal(plan.can_confirm, true, 'expected unambiguous transfer plan');
assert(Array.isArray(plan.mappings) && plan.mappings.length > 0, 'expected mapping summary');
assert.equal(plan.binding['jaw.inner'], moving.part);
assert.equal(plan.binding['forearm.r'], 'elbow_joint');
assert.equal(pattern.source_entity_id, donor.entity_id);
assert.match(pattern.source_revision, /^[a-f0-9]{16}$/);
const limited = structuredClone(pattern);
limited.tracks['forearm.r'].angles_deg[3] = 76;
const refused = mcp(project, { op: 'action', action, pattern: limited }).evidence;
assert.equal(refused.can_confirm, false);
assert(refused.conflicts.some(c => c.kind === 'limit_exceeded' && c.part === 'elbow_joint'));
assert.equal(refused.changes, undefined);
assert.deepEqual(plan.pixel_only_parts, []);
save('plan.json', plan);
const id = 'transfer';
const draft = mcp(project, { mode: 'trial', base_revision: revision, operation_id: id, changes: plan.changes });
assert.equal(draft.entry.candidate_revision, plan.candidate_revision);
const trial = cli(project, { op: 'trial', operation_id: id });
assert(trial.eligible);
save('trial.json', trial);
const { build } = cli(project, { op: 'artifacts' }, id);
for (const [rep, item] of Object.entries(build.representations)) {
  run(['check', join(project, item.asset.pack_path)]);
  qa(join(project, item.vxc_path), rep, ['--clip', action, ...(rep === 'solid' ? ['--diag-views'] : [])]);
}
// Anchors can agree even when a drawing is empty or a wheel crosses the grip.
// Check the actual visible pixels and follow two picked particle centers.
const locations = rep => read(join(project, build.representations[rep].asset.locations_path));
const { frames } = locations('front');
const { parts } = locations('solid');
const fingers = [moving.part, reference.part];
const beats = pinches.flatMap(i => [i, i + 1]);
const times_ms = beats.map(i => donor.actions[action].beats_ms[i]);
const tips = fingers.map(part => parts[part].rest_origin.map((x, i) => x + parts[part].anchors.grip[i]));
const origin = tips[0].map((x, i) => (x + tips[1][i]) / 2);
const traces = fingers.map((part, i) => {
  const direction = tips[i].map((x, j) => x - origin[j]);
  const { marker } = cli(project, { op: 'pick', rep: 'solid', origin, direction }, id).evidence;
  assert.equal(marker?.part, part, 'expected to see ' + part + ' across the open grip');
  const { samples } = cli(project, { op: 'trace', rep: 'solid', action, marker, times_ms }, id).evidence;
  return { marker, samples };
});
const contacts = beats.map((beat, i) => {
  const frame = frames.find(f => f.action === action && f.beat === beat);
  const [a, b] = fingers.map(part => frame.parts[part]);
  assert(a.visible > 0 && b.visible > 0);
  // Visible runs are [row, start, exclusive end]. Require a shared pixel edge.
  const adjacent = a.runs.some(([y, l, r]) => b.runs.some(([row, u, v]) =>
    y === row ? l === v || r === u : Math.abs(y - row) === 1 && l < v && u < r));
  const [p, q] = traces.map(trace => trace.samples[i].location.position);
  const distance = Math.hypot(...p.map((x, j) => x - q[j]));
  const closed = pinches.includes(beat);
  assert.equal(adjacent, closed);
  assert(closed ? distance < 0.5 : distance > 7.9, 'sampled gap at beat ' + beat + ' = ' + distance);
  return { beat, adjacent, distance };
});
save('contacts.json', { origin, traces, contacts });

if (render) {
  save('review.json', cli(project, { op: 'render', action, times_ms: [0, 300, 400, 700, 800, 1200],
    views_deg: [[0, 0], [160, 21]], size: [580, 540], detail: 'full' }, id));
}

// Break just one angle in a separate project. A single allowed adjustment
// must recover the exact source, including its frame choices in both pinches.
const broken = read(join(project, 'sources', plan.candidate_revision + '.json'));
assert.equal(broken.action_provenance[action].source_revision, pattern.source_revision);
assert.equal(broken.action_provenance[action].binding['jaw.inner'], moving.part);
const before = read(join(project, 'sources', revision + '.json'));
assert.deepEqual(broken.parts, before.parts);
assert.deepEqual(broken.representations.solid.nodes, before.representations.solid.nodes);
broken.actions[action].angles_deg[moving.part][pinches[0]] = 0;
const repair = join(work, 'repair');
const base = mcp(repair, { mode: 'create', source: broken, policy }).revision;
const fix = mcp(repair, { mode: 'repair', base_revision: base, operation_id: 'grip', budget: 4 });
const proof = cli(repair, { op: 'trial', operation_id: 'grip' });
assert.deepEqual(Object.keys(proof.before.checks).filter(k => proof.before.checks[k].status === 'fail'),
  ['closed.front3', 'closed.solid3']);
assert(proof.eligible);
assert.equal(proof.attempts.length, 1);
assert.equal(fix.entry.candidate_revision, plan.candidate_revision);
assert.equal(cli(project, { op: 'history' }).active_revision, revision);
save('repair.json', proof);
save('result.json', { active: revision, candidate: plan.candidate_revision,
  checks: Object.keys(trial.after.checks).length, operations });
console.log('Transfer and repair verified. Both drafts await review.', work);
