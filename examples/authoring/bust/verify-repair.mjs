// node examples/authoring/bust/verify-repair.mjs [--exercise-recovery]
// Requires the development CLI, GPU rendering and ffmpeg. Keep the proposal pending
// in project/. Optional automated acceptance runs only on a disposable offline copy.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(here, '../../..');
const cli = process.env.VOXLET_BIN || join(root, 'target/debug/voxlet');
const out = join(root, 'target/p1-qa');
mkdirSync(out, { recursive: true });
const work = mkdtempSync(join(out, 'gh-repair-'));
const project = join(work, 'project');
console.log(work);
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const run = (...args) => execFileSync(cli, args, { encoding: 'utf8', maxBuffer: 16 << 20, stdio: 'pipe' });
function save(name, data) {
  const path = join(work, name + '.json');
  writeFileSync(path, JSON.stringify(data, null, 2));
  return path;
}
const query = (req, draft, dir = project) => JSON.parse(run('entity', 'query', dir, '--request',
  JSON.stringify(req), ...(draft ? ['--draft', draft] : [])));
const edit = (path, dir = project) => JSON.parse(run('entity', 'edit', dir, '--request', path));
const history = dir => query({ op: 'history' }, null, dir);

const source = read(join(here, 'courier.json'));
const manifest = read(join(here, 'calibration.json'));
const { projection, ...camera } = manifest.frozen_camera;
const { auto_tour, secondary_motion, ...render } = manifest.frozen_render;
assert.equal(projection, 'orthographic');
assert(!auto_tour && !secondary_motion);
const rep = 'solid', action = 'turn_live', part = 'eye_corner.l', anchor = 'eye_outer.l';
const px = camera.size[1] / camera.ortho_height;
const fitAngles = manifest.views.filter(v => v.role === 'fit').map(v => v.yaw_deg);
assert.deepEqual(fitAngles, [-90, -60, -30, 0, 30, 60, 90]);
assert.deepEqual(manifest.views.filter(v => v.role === 'holdout').map(v => v.yaw_deg), [-45, 45]);

run('entity', 'build', join(here, 'courier.json'), '--out', project, '--checks', join(here, 'checks.json'));
const base_revision = history(project).active_revision;
const views = {};
// A separate, local ocular study. Keep both eyes out of registration. Preserve
// the atlas crop, frozen transform and held-out labels from the source study.
for (const { view_id, role, yaw_deg, time_ms, reference, landmarks, allow_fit } of manifest.views) {
  assert.equal(allow_fit, role === 'fit');
  assert.equal(time_ms, (yaw_deg + 90) * 10);
  const file = reference.path_hint;
  assert(['courier.png', 'courier-near.png'].includes(file));
  copyFileSync(join(here, file), join(project, file));
  const [x, y, width] = reference.crop_rect;
  const framing = manifest.initial_framing;
  const { top, bottom } = framing.atlases[file];
  const scale = px * framing.model_height / (bottom - top);
  const tx = camera.size[0] / 2 - (x + width / 2) * scale;
  const ty = camera.size[1] / 2 - (framing.model_top_z - camera.target[2]) * px - (y + top) * scale;
  const anchors = [];
  for (const [id, [a, b]] of Object.entries(landmarks)) {
    const eye = id.startsWith('eye_outer.');
    if (role === 'holdout' && !eye) continue;
    anchors.push({ id, role: eye ? 'validation' : 'fit', image_px: [a, b],
      canvas_px: [tx + a * scale, ty + b * scale], visible: true });
  }
  views[view_id] = { view_id, role, yaw_deg, time_ms, reference, camera, render, anchors,
    locked: true, locked_transform: { scale, tx, ty, rotation_rad: 0 } };
}
const saved = edit(save('register', { mode: 'save_calibration', operation_id: 'eyes', base_revision,
  project: { schema_version: 1, entity_id: source.entity_id, entity_revision: base_revision, views } }));
const { calibration_revision } = saved;
const bindings = Object.fromEntries(['l', 'r'].map(side => ['eye_outer.' + side, {
  part: 'eye_corner.' + side, particle: { kind: 'point', patch: 'lash', point_id: 'outer_' + side },
}]));
const deviation = { op: 'calibration_deviation', action, rep, bindings };
const fit = query({ ...deviation, fitting_mode: true });
save('fit', fit);
assert.equal(fit.calibration_revision, calibration_revision);
assert.deepEqual(fit.views.map(v => views[v.view_id].yaw_deg).sort((a, b) => a - b), fitAngles);

// Move a compact neighbourhood of the outer lash at one observed fit angle.
// Project the residual back into the head plane, capped at two display pixels.
// No key, target coordinate or optimizer input comes from either holdout.
const focus = fit.views.find(v => views[v.view_id].yaw_deg === -60);
const group = focus.regions[anchor].probe_region.groups[0];
assert.equal(group.revision, base_revision);
assert.equal(group.part, part);
const { patch, point_id } = bindings[anchor].particle;

const { px_delta: [dx, dy], px_error } = focus.anchor_errors.find(a => a.anchor_id === anchor);
const yaw = views[focus.view_id].yaw_deg;
const head = source.drivers.face_angle.samples.find(sample => sample.input === yaw);
const angle = (yaw + head.value.value) * Math.PI / 180;
const step = Math.min(1, 2 / px_error) / px;
const pos_delta = [-dx * Math.cos(angle) * step, dx * Math.sin(angle) * step, dy * step];
// A projected disc can overlap the centre of an adjacent dot. Bind the edit
// to the named point and check that the actual hit lies in its neighbourhood.
const patches = source.representations[rep].nodes[part].patches;
const centre = patches[patch].shape.points[point_id].pos;
const deltas = [];
for (const [patch, { shape }] of Object.entries(patches)) {
  for (const [point_id, dot] of Object.entries(shape.points)) {
    const distance = Math.hypot(...dot.pos.map((x, i) => x - centre[i]));
    const weight = Math.max(0, 1 - distance / 0.32);
    if (weight > 0) deltas.push({ address: { kind: 'named', patch, point_id },
      pos_delta: pos_delta.map(d => d * weight) });
  }
}
assert(deltas.some(({ address: a }) => a.patch === group.patch && group.ids.includes(a.point_id)));
const name = 'local_eye_adjustment';
const changes = [{ rep, ops: [
  { op: 'upsert_morph_target', part, name, spec: { base_geometry_revision: base_revision,
    part, deltas } },
  { op: 'upsert_driver', part, driver_id: name, spec: { rep, scope: 'view_relative',
    input: source.drivers.nose_angle.input, target: { kind: 'morph_weight', part, target: name },
    samples: fitAngles.map(input => ({ input, value: { kind: 'scalar', value: Number(input === yaw) } })),
  } },
] }];
const trial = edit(save('freeze', { mode: 'trial', operation_id: 'freeze', base_revision, changes }));
assert(trial.entry.eligible);
const candidate_revision = trial.entry.candidate_revision;
console.log('frozen', { base_revision, calibration_revision, candidate_revision, yaw, pos_delta });
const base = query(deviation);
let candidate;
try {
  candidate = query(deviation, 'freeze');
} finally {
  // Only the guarded proposal can remain available for review.
  edit(save('discard-freeze', { mode: 'discard', operation_id: 'freeze', base_revision }));
}
save('base', base);
save('candidate', candidate);
assert.equal(base.entity_revision, base_revision);
assert.equal(candidate.entity_revision, candidate_revision);
assert.equal(candidate.calibration_revision, calibration_revision);
assert.equal(candidate.calibration_base_revision, base_revision);
assert.equal(base.views.length, 9);
assert.equal(candidate.views.length, base.views.length);

const operation_id = 'adjust';
const spec = { base_revision, calibration_revision, allowed_reps: [rep], allowed_parts: [part],
  allowed_ops: ['upsert_morph_target', 'upsert_driver'], max_budget: 2, mutations: changes,
  reason: 'The visible outer lash misses its registered mark at -60 degrees.',
  expected_improvement: 'Reduce the left outer corner error without moving the silhouette or other features.' };
const proposal = save('proposal', { mode: 'propose_calibration', operation_id, base_revision, spec,
  base_deviation: base, candidate_deviation: candidate });
const { entry } = edit(proposal);
const { calibration_audit: audit } = query({ op: 'trial', operation_id });
save('audit', audit);
console.log('audit', audit.stop_reason, entry.eligible, audit.holdout_passed);
assert(entry.eligible && audit.eligible_for_human_review && audit.holdout_passed && !audit.neighbor_regressed);
assert.equal(entry.candidate_revision, candidate_revision);
assert.deepEqual(edit(proposal).entry, entry);
assert.equal(history(project).active_revision, base_revision);

// Outside a small disc around the base projection, all four channels are
// protected. Angles where the new driver is zero protect the entire image.
function pixels(image) {
  const bytes = execFileSync('ffmpeg', ['-nostdin', '-v', 'error', '-i', join(project, image.path),
    '-frames:v', '1', '-f', 'rawvideo', '-pix_fmt', 'rgba', '-'], { maxBuffer: 4 << 20 });
  assert.equal(bytes.length, camera.size[0] * camera.size[1] * 4);
  return bytes;
}
function comparePixels(before, after) {
  if (before.image.image_id === after.image.image_id) return 0;
  const { yaw_deg } = views[before.view_id];
  assert(yaw_deg > -90 && yaw_deg < -30, before.view_id + ': protected frame changed');
  const [cx, cy] = before.regions[anchor].projected;
  const a = pixels(before.image), b = pixels(after.image);
  let changed = 0;
  for (let i = 0; i < a.length; i += 4) {
    if (a.readUInt32LE(i) === b.readUInt32LE(i)) continue;
    const x = (i / 4) % camera.size[0], y = Math.floor(i / 4 / camera.size[0]);
    assert(Math.hypot(x - cx, y - cy) <= 16, before.view_id + ': protected pixel changed at ' + [x, y]);
    changed++;
  }
  return changed;
}
const angles = base.views.map(v => {
  const next = candidate.views.find(n => n.view_id === v.view_id);
  const changed = comparePixels(v, next);
  const capture = v.image.capture;
  assert.deepEqual(next.image.capture, capture);
  assert.equal(capture.active_params.head_turn, views[v.view_id].yaw_deg);
  assert.equal(capture.budget, render.particle_budget);
  const drawn = capture.allocations.reduce((sum, item) => sum + item.drawn, 0);
  assert(drawn <= capture.budget && capture.allocations.every(a => a.drawn === a.total));
  assert.equal(next.contour_iou, v.contour_iou);
  assert.equal(next.round_trip_flicker, v.round_trip_flicker);
  const errors = v.anchor_errors.map(({ anchor_id, px_error: before }) => {
    const after = next.anchor_errors.find(e => e.anchor_id === anchor_id).px_error;
    assert(after <= before);
    if (v.view_id === focus.view_id) assert(changed > 0 && after < before);
    return { anchor_id, before, after };
  });
  console.log(v.view_id, errors.map(e => [e.before, e.after]), changed, 'pixels changed');
  return { id: v.view_id, role: v.role, changed, drawn, errors, contour_iou: v.contour_iou,
    unknown: next.unknown_items };
});

// The policy owns required action views and motion/contact checks. Compare
// the actual renders and measurements, not only the candidate's pass flag.
const policy = read(join(here, 'checks.json'));
const checks = draft => query({ op: 'checks' }, draft).evidence.checks;
const baseline = checks();
assert.deepEqual(Object.keys(baseline).sort(), Object.keys(policy.rules).sort());
assert(Object.values(baseline).every(r => r.status === 'pass'));
assert.deepEqual(checks(operation_id), baseline);
const review = structuredClone(candidate.review);
const required = Object.values(policy.views);
// In addition to the required control frames, inspect the live correction
// in motion and protect the blink, smile and open-mouth parameter peaks.
const peaks = Object.values(source.actions[action].param_tracks).flatMap(keys =>
  keys.filter(k => k.value > 0).map(k => k.ms));
for (const time_ms of new Set([focus.time_ms, ...peaks])) {
  required.push({ action, time_ms, size: camera.size, view_deg: [camera.yaw_deg, camera.pitch_deg] });
}
const actions = [];
for (const clip of new Set(required.map(v => v.action))) {
  const goals = required.filter(v => v.action === clip);
  const req = { op: 'render', reps: [rep], action: clip, times_ms: goals.map(v => v.time_ms).sort((a, b) => a - b),
    views_deg: [goals[0].view_deg], size: goals[0].size, detail: 'full', particle_budget: render.particle_budget };
  const a = query(req).frames;
  const b = query(req, operation_id).frames;
  assert.equal(a.length, goals.length);
  assert.equal(b.length, a.length);
  for (const [i, frame] of b.entries()) {
    assert.deepEqual(frame.image.capture, a[i].image.capture);
    const currentYaw = frame.image.capture.active_params?.head_turn;
    if (clip !== action || !(currentYaw > -90 && currentYaw < -30)) {
      assert.equal(frame.image.image_id, a[i].image.image_id);
    }
    review.images[rep].push(frame.image);
    actions.push({ clip, ms: frame.time_ms, before: a[i].image.path, after: frame.image.path, points: frame.particles,
      base_render_ms: a[i].render_ms, candidate_render_ms: frame.render_ms });
  }
}
const scene = (draft, dir = project) => {
  const build = query({ op: 'artifacts' }, draft, dir).build;
  const { vxc_path, asset } = build.representations[rep];
  for (const path of [vxc_path, asset.pack_path]) run('check', join(dir, path));
  return readFileSync(join(dir, vxc_path));
};
const beforeScene = scene(), afterScene = scene(operation_id);
const frozenSource = id => read(join(project, 'sources', id + '.json'));
const original = frozenSource(base_revision), edited = frozenSource(candidate_revision);
delete edited.source.drivers[name];
delete edited.source.representations[rep].morph_targets[name];
assert.deepEqual(edited.groups, original.groups);
assert.deepEqual(edited.source, original.source);
const report = { base_revision, candidate_revision, calibration_revision, operation_id, angles, actions,
  vxc_bytes: [beforeScene.length, afterScene.length], changed_points: deltas.length,
  checks: Object.keys(baseline), review: 'pending' };
save('report', report);

// Supply the human reviewer with a local request template and the matching
// rollback request. Never sign or activate anything in the review project.
const accept = { mode: 'accept', operation_id, candidate_revision, base_revision, review };
const restore = save('restore', { mode: 'restore', operation_id: 'revert',
  base_revision: candidate_revision, revision: base_revision });
const approval = save('accept-after-review', accept);
console.log('Review pending. After inspecting the captures, fill reviewer in', approval);
if (process.argv.includes('--exercise-recovery')) {
  const offline = join(work, 'automated-test-only');
  cpSync(project, offline, { recursive: true });
  const failure = (request, expected) => {
    const path = save('test-rejection', request);
    assert.throws(() => edit(path, offline), error => expected.test(error.stderr));
    assert.equal(history(offline).active_revision, base_revision);
  };
  failure(accept, /need a reviewer/);
  const test = structuredClone(accept);
  test.review.reviewer = 'AUTOMATED TEST ONLY - no human approval';
  const incomplete = structuredClone(test);
  incomplete.review.images[rep] = incomplete.review.images[rep].filter(
    p => views[p.capture.view_id]?.role !== 'holdout');
  failure(incomplete, /missing calibrated capture/);
  const file = join(offline, views[focus.view_id].reference.path_hint);
  const bytes = readFileSync(file);
  writeFileSync(file, Buffer.concat([bytes, Buffer.from('changed')]));
  failure(test, /changed calibration reference/);
  writeFileSync(file, bytes);
  const request = save('automated-test-only/test-confirm', test);
  const accepted = edit(request, offline);
  assert.equal(accepted.active_revision, candidate_revision);
  assert.deepEqual(edit(request, offline).entry, accepted.entry);
  assert.deepEqual(scene(null, offline), afterScene);
  const replay = dir => query(deviation, null, dir).views.map(v => v.image.image_id);
  assert.deepEqual(replay(offline), candidate.views.map(v => v.image.image_id));
  const restored = edit(restore, offline);
  assert.equal(restored.active_revision, base_revision);
  assert.equal(restored.calibration_revision, calibration_revision);
  assert.deepEqual(scene(null, offline), beforeScene);
  assert.deepEqual(replay(offline), base.views.map(v => v.image.image_id));
  assert.equal(history(project).active_revision, base_revision);
  console.log('Offline automated confirmation, retry and restore passed. Review project remains pending.');
}
