// node examples/authoring/bust/verify-detail.mjs [live/…/scene.vxc]
// Requires the frozen local courier.json for point identities, the dev CLI, GPU and ffmpeg.
// Neither the original art nor validation landmarks are read by this study.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(here, '../../..');
const bin = process.env.VOXLET_BIN || join(root, 'target', 'debug', 'voxlet');
const results = join(root, 'target', 'p1-qa');
mkdirSync(results, { recursive: true });
const work = mkdtempSync(join(results, 'studio-detail-'));
console.log(work);
const run = (...args) => execFileSync(bin, args, { encoding: 'utf8' });
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const digest = path => createHash('sha256').update(readFileSync(path)).digest('hex');
const source = join(here, 'courier.json');
const { frozen_camera, frozen_render, l5_frozen_targets, build_baseline } = read(join(here, 'calibration.json'));
const revision = build_baseline.live_revision;
assert.equal(digest(source), build_baseline.source_sha256,
  'Expected the frozen local courier.json for ' + revision);
const model = read(source);
let scene = process.argv[2];
if (!scene) {
  const project = join(work, 'live');
  run('entity', 'build', source, '--out', project, '--checks', join(here, 'checks.json'));
  assert.equal(JSON.parse(run('entity', 'query', project, '--request', '{"op":"checks"}')).revision, revision);
  scene = join(project, read(join(project, 'entity-build.json')).primary_vxc_path);
}
const sceneSha256 = digest(scene);
assert.equal(sceneSha256, build_baseline.scene_sha256,
  'Expected the frozen turn_live scene');
const { size: [width, height], target, ortho_height } = frozen_camera;
assert.deepEqual([frozen_camera.yaw_deg, frozen_camera.pitch_deg, frozen_camera.parallax], [0, 0, 0]);
assert.equal(frozen_render.shading, 'raw');
assert.equal(frozen_render.outline, false);
const views = Array.from({ length: 181 }, (_, i) => ({
  time_ms: i * 10, view_id: 't' + String(i).padStart(3, '0'), role: 'holdout',
}));
const manifest = join(work, 'samples.json');
writeFileSync(manifest, JSON.stringify({ views, frozen_camera, frozen_render }));
const out = join(work, 'frames');
run('render-qa', scene, '--out', out, '--clip', 'turn_live', '--width', String(width),
  '--height', String(height), '--upscale', '1', '--seek-ms', '900', '--gif-frames', '0',
  '--calibration-compare', manifest);
const report = read(join(out, 'calibration-compare-report.json'));
assert.equal(report.overlay_included, false);
assert.equal(report.views.length, views.length);
for (const [i, frame] of report.views.entries()) {
  assert.equal(frame.image, 'cal-' + views[i].view_id + '.png');
  assert.equal(frame.sampled_ms, views[i].time_ms);
  assert.equal(frame.clip, 'turn_live');
  assert.equal(frame.overlay_included, false);
  assert.deepEqual(frame.camera_target, target);
  assert.equal(frame.ortho_height, ortho_height);
  assert.equal(frame.shading, frozen_render.shading);
  assert.equal(frame.outline, frozen_render.outline);
  assert.equal(frame.lod_bias, frozen_render.lod_bias);
  assert.equal(frame.active_surfels, 45452);
  assert(Number.isFinite(frame.round_trip_flicker) && frame.round_trip_flicker >= 0);
}

// Track immutable source IDs through the turn pivot and its view-relative child.
// The fixed camera looks along +Y. At zero pitch and yaw the pivot angle is
// the driver's azimuth. Ignore eyelids and pupils throughout a blink, including
// the neighboring windows that straddle it. Hair remains measurable then.
const tracks = model.actions.turn_live.param_tracks;
const nodes = model.representations.solid.nodes;
const scale = height / ortho_height;
const dark = 132; // The green-channel pigment cutoff used by reconstruct.mjs.
const sample = (keys, t, x, y) => {
  const i = keys.findIndex(k => x(k) >= t);
  assert(i >= 0);
  if (!i) return y(keys[0]);
  const a = keys[i - 1], b = keys[i];
  return y(a) + (y(b) - y(a)) * (t - x(a)) / (x(b) - x(a));
};
const param = (keys, ms) => sample(keys, ms, k => k.ms, k => k.value);
const features = [];
for (const [part, { patches, offset }] of Object.entries(nodes)) {
  const region = part === 'hair.front' ? 'hair' : part.startsWith('eyelid.') ? 'eyeliner'
    : part.startsWith('eye_corner.') ? 'eye' : null;
  if (!region) continue;
  for (const { shape } of Object.values(patches)) {
    for (const [id, p] of Object.entries(shape.points)) {
      if (p.material.rgb[1] >= dark) continue;
      const [x, y, z] = p.pos.map((v, k) => v + offset[k] + nodes.turn.offset[k]);
      const row = Math.floor(height / 2 - scale * (z - target[2]));
      features.push({ x, y, row, normal: p.normal, id: part + '/' + id, region, side: part.at(-1) });
    }
  }
}

// reconstruct.mjs cuts convex horizontal cross sections. At zero pitch a
// back-facing feature is on the opposite side of its ring. Front-facing is
// only a candidate for visibility: nearby pigment may support or hide a
// projected sample, and the rendered PNG contains no per-point identities.
function measure(frame, rgb) {
  const ms = frame.sampled_ms;
  const yaw = param(tracks.head_turn, ms);
  const blink = param(tracks.blink, ms);
  const head = yaw + sample(model.drivers.face_angle.samples, yaw, k => k.input, k => k.value.value);
  const c = Math.cos(head * Math.PI / 180), s = Math.sin(head * Math.PI / 180);
  const farSide = yaw < 0 ? 'r' : yaw > 0 ? 'l' : null;
  const far = { side: farSide, predicted: 0, supported: 0 };
  const levels = new Int16Array(features.length).fill(-1);
  for (const [i, p] of features.entries()) {
    if (blink > 0 && p.region !== 'hair') continue;
    if (p.normal[0] * s + p.normal[1] * c >= 0) continue;
    const column = Math.floor(width / 2 + scale * (p.x * c - p.y * s - target[0]));
    const pixel = p.row * width + column;
    assert(p.row > 0 && p.row < height - 1 && column > 0 && column < width - 1);
    let sum = 0;
    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) sum += rgb[3 * (pixel + dy * width + dx) + 1];
    }
    levels[i] = Math.round(sum / 9);
    if (p.region === 'eye' && p.side === farSide) {
      far.predicted++;
      if (levels[i] < dark) far.supported++;
    }
  }
  far.status = !farSide ? 'frontal' : blink > 0 ? 'blink' : !far.predicted ? 'occlusion_candidate'
    : far.supported ? 'dark_support' : 'unknown';
  return { levels, record: { ms, yaw, head, blink, far, roundTrip: frame.round_trip_flicker } };
}

// A one-frame dropout requires dark neighbors at the SAME source point.
// Count a brightness reversal only up to the smaller change on either side.
const stats = Object.fromEntries(['eyeliner', 'hair'].map(key => [key, {
  eligible: 0, darkNeighbors: 0, dropouts: 0, histogram: new Uint32Array(256), peak: null,
}]));
function compare(prev, cur, next) {
  const losses = { eyeliner: 0, hair: 0 };
  for (const [i, p] of features.entries()) {
    const stat = stats[p.region];
    if (!stat) continue;
    const a = prev.levels[i], b = cur.levels[i], c = next.levels[i];
    if (a < 0 || b < 0 || c < 0) continue;
    stat.eligible++;
    if (a < dark && c < dark) {
      stat.darkNeighbors++;
      if (b >= dark) { stat.dropouts++; losses[p.region]++; }
    }
    const jump = (b - a) * (b - c) > 0 ? Math.min(Math.abs(b - a), Math.abs(b - c)) : 0;
    stat.histogram[jump]++;
    if (!stat.peak || jump > stat.peak.jump) {
      stat.peak = { jump, ms: cur.record.ms, point: p.id, green: [a, b, c] };
    }
  }
  cur.record.dropouts = losses;
}

// Decode the actual uncomposited PNGs in order and keep just three generations
// of tracked channel levels. Truncated or extra frames invalidate the report.
const decoder = spawn('ffmpeg', ['-v', 'error', '-i', join(out, 'cal-t%03d.png'),
  '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], { stdio: ['ignore', 'pipe', 'inherit'] });
const done = once(decoder, 'close');
const pixels = Buffer.alloc(width * height * 3);
const records = [];
let offset = 0, prev, cur;
for await (let chunk of decoder.stdout) {
  while (chunk.length) {
    const n = chunk.copy(pixels, offset);
    chunk = chunk.subarray(n);
    offset += n;
    if (offset !== pixels.length) continue;
    const next = measure(report.views[records.length], pixels);
    if (prev) compare(prev, cur, next);
    prev = cur;
    cur = next;
    records.push(next.record);
    offset = 0;
  }
}
assert.equal((await done)[0], 0);
assert.equal(offset, 0);
assert.equal(records.length, views.length);

for (const stat of Object.values(stats)) {
  assert(stat.darkNeighbors > 0, 'No comparable details');
  stat.dropoutRatio = stat.dropouts / stat.darkNeighbors;
  let count = 0;
  stat.p99Jump = stat.histogram.findIndex(n => (count += n) >= stat.eligible * 0.99);
  delete stat.histogram;
}
const intervals = [];
for (const { ms, far } of records) {
  if (far.status === intervals.at(-1)?.status) intervals.at(-1).endMs = ms;
  else intervals.push({ status: far.status, startMs: ms, endMs: ms });
}
const summary = {
  revision, sceneSha256, frames: records.length, stepMs: 10, intervals, stats,
  maxRoundTrip: Math.max(...records.map(r => r.roundTrip)),
  changedFrames: records.filter(r => r.roundTrip > 0).length,
  limit: l5_frozen_targets.max_round_trip_flicker,
  scope: 'Only reverse-order RGBA changes have a frozen limit. Dark support and 3x3 mean green reversals are diagnostic proxies. Geometric occlusion, resemblance and visible flicker require visual review.',
};
writeFileSync(join(work, 'detail.json'), JSON.stringify({ summary, records }, null, 2));
console.log(JSON.stringify(summary, null, 2));
assert(summary.maxRoundTrip <= summary.limit, 'Same-pose change exceeds the frozen limit');
