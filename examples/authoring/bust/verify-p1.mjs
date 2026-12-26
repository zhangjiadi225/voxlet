// From the repository root, use node examples/authoring/bust/verify-p1.mjs [--render].
// Explicit rendering is local GPU evidence. Visual approval remains a separate step.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(here, '..', '..', '..');
const bin = process.env.VOXLET_BIN || join(root, 'target', 'debug', 'voxlet');
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const run = (...args) => execFileSync(bin, args, { encoding: 'utf8', maxBuffer: 8 << 20 });
assert(existsSync(bin), 'Build a development voxlet CLI before running this script');
const results = join(root, 'target', 'p1-qa');
mkdirSync(results, { recursive: true });
const work = mkdtempSync(join(results, 'studio-bust-'));
const control = read(join(here,'turntable-control.json'));
// The repository contains the control rig and the procedure, never local artwork.
build(join(here,'entity.json'),'template');
if (process.argv.includes('--template-only')) {
  assert(!process.argv.includes('--render'), 'Rendering requires the local study');
  process.exit(0);
}
const manifest = join(here,'calibration.json');
assert(existsSync(manifest), 'Local study files required. Use --template-only for a clean checkout.');
const { views, frozen_camera, frozen_render, l5_frozen_targets, initial_framing } = read(manifest);
assert.deepEqual({frozen_camera, frozen_render, l5_frozen_targets}, {
  frozen_camera:control.frozen_camera, frozen_render:control.frozen_render, l5_frozen_targets:control.l5_frozen_targets,
});
const art = new Map();
for (const view of views) {
  const { path_hint: name, natural_size, content_id, crop_rect: [x,y,w,h] } = view.reference;
  assert(['courier.png', 'courier-near.png'].includes(name));
  if (!art.has(name)) {
    const bytes = readFileSync(join(here, name));
    let digest = 0xcbf29ce484222325n;
    for (const b of bytes) digest = BigInt.asUintN(64, (digest ^ BigInt(b)) * 0x100000001b3n);
    art.set(name, { hash: digest.toString(16).padStart(16,'0'), size: [bytes.readUInt32BE(16), bytes.readUInt32BE(20)] });
  }
  assert.equal(content_id, art.get(name).hash);
  assert.deepEqual(natural_size, art.get(name).size);
  assert(x >= 0 && y >= 0 && w > 0 && h > 0 && x+w <= natural_size[0] && y+h <= natural_size[1]);
  for (const [ix,iy] of Object.values(view.landmarks)) assert(ix >= x && ix < x+w && iy >= y && iy < y+h);
  assert.equal(view.time_ms, (view.yaw_deg + 90) * 10);
  assert.equal(view.allow_fit, view.role === 'fit');
}
const angles = role => views.filter(v => v.role === role).map(v => v.yaw_deg);
assert.deepEqual(angles('fit'), [-90,-60,-30,0,30,60,90]);
assert.deepEqual(angles('holdout'), [-45,45]);
assert.deepEqual(views.filter(v => v.allow_fit).map(({yaw_deg,time_ms})=>({yaw_deg,time_ms})),control.angle_to_time_ms);
assert.deepEqual(views.filter(v => !v.allow_fit).map(({yaw_deg,time_ms})=>({yaw_deg,time_ms})),control.holdout_probe_times_ms);

function build(file, name) {
  const project = join(work, name);
  run('entity','build',file,'--out',project,'--checks',join(here,'checks.json'));
  const report = read(join(project, 'entity-build.json'));
  const path = join(project, report.primary_vxc_path);
  const { evidence, revision } = JSON.parse(run('entity','query',project,'--request','{"op":"checks"}'));
  assert.deepEqual(Object.keys(evidence.checks).sort(), Object.keys(read(join(here,'checks.json')).rules).sort());
  for (const [id, result] of Object.entries(evidence.checks)) assert.equal(result.status, 'pass', id);
  assert.equal(JSON.parse(run('check',path,'--json')).ok, true);
  const { actors, counts } = JSON.parse(run('inspect',path,'--summary','--json'));
  for (const id of [control.raw_action,control.control_action]) {
    const clip = actors[0].clips.find(c => c.id === id);
    assert.equal(clip.duration_ms,1800);
    assert.equal(clip.mode,'Once');
  }
  console.log(name, revision, counts.surfel_points, 'oriented points', path);
  return {path, revision};
}

const courier = read(join(here,'courier.json'));
const {path:live,revision} = build(join(here,'courier.json'),'live');
for (const driver of Object.values(courier.drivers)) {
  if (driver.input.kind === 'view_azimuth_deg') {
    assert.deepEqual(driver.samples.map(s => s.input), angles('fit'));
  }
}
// Strip live-only bindings when comparing unmodified and baked tracks. This
// prevents the runtime's per-view correction from affecting either control.
courier.schema_version = 3;
delete courier.params;
delete courier.drivers;
delete courier.actions.turn_live;
delete courier.representations.solid.morph_targets;
const controls = join(work,'fixed.json');
writeFileSync(controls, JSON.stringify(courier));
const {path:fixed} = build(controls,'fixed');
if (process.argv.includes('--render')) {
  const tiers = [
    ['turn_raw'], ['turn_helper_control'], ['turn_live'],
    ['anime', {shading:'anime'}], ['outline', {outline:true}],
    ['limited', {particle_budget:6500}],
  ];
  for (const [label, change] of tiers) {
    const clip = change ? 'turn_live' : label;
    const out = join(work,label);
    const settings = {...frozen_render, ...change};
    const config = join(work,label+'.json');
    writeFileSync(config, JSON.stringify({views, frozen_camera, frozen_render:settings}));
    run('render-qa',clip === 'turn_live' ? live : fixed,'--out',out,
      '--clip',clip,'--width','640','--height','640','--upscale','1',
      '--seek-ms','900','--gif-frames','0','--calibration-compare',config,
      ...(label === 'turn_live' ? ['--dual-view'] : []));
    const report = read(join(out,'calibration-compare-report.json'));
    assert.equal(report.overlay_included,false);
    assert.equal(report.views.length,views.length);
    for (const {view_id, time_ms, role} of views) {
      const frame = report.views.find(v => v.view_id === view_id);
      assert.equal(frame.role, role);
      assert.equal(frame.clip, clip);
      assert.equal(frame.time_ms, time_ms);
      assert.equal(frame.sampled_ms, time_ms);
      assert.equal(frame.overlay_included, false);
      assert.deepEqual(frame.camera_target, frozen_camera.target);
      assert.equal(frame.ortho_height, frozen_camera.ortho_height);
      assert.equal(frame.shading, settings.shading);
      assert.equal(frame.outline, settings.outline);
      assert.equal(frame.lod_bias, frozen_render.lod_bias);
      assert(Number.isFinite(frame.round_trip_flicker) &&
        frame.round_trip_flicker <= l5_frozen_targets.max_round_trip_flicker);
      assert(existsSync(join(out,frame.image)));
      assert(frame.active_surfels > 0 && frame.active_surfels <= settings.particle_budget && frame.frame_ms > 0);
    }
    if (label === 'turn_live') {
      const dual = read(join(out,'dual-view-report.json'));
      assert.equal(dual.order_invariant, true);
      assert.equal(dual.pixels_match, true);
    }
    const times = report.views.map(v=>v.frame_ms).sort((a,b)=>a-b);
    console.log(label, report.views.length, 'frames, median ms', times[4].toFixed(3),
      'active points', report.views[0].active_surfels, out);
  }
}

// Score independent projections with the stored transform. Registration points
// never enter this score. A missing hit is a gap, not a zero-distance success.
if (process.argv.includes('--render')) {
  const project = join(work, 'live');
  const {projection,...camera} = frozen_camera;
  const {auto_tour,secondary_motion,...render} = frozen_render;
  const locked = {};
  for (const name of art.keys()) copyFileSync(join(here,name),join(project,name));
  for (const {view_id, role, yaw_deg, time_ms, reference, landmarks} of views) {
    const [x,y,w] = reference.crop_rect;
    const {top,bottom} = initial_framing.atlases[reference.path_hint];
    const px = camera.size[1] / camera.ortho_height;
    const scale = px * initial_framing.model_height / (bottom-top);
    const tx = camera.size[0]/2 - (x+w/2)*scale;
    const ty = camera.size[1]/2 - (initial_framing.model_top_z-camera.target[2])*px - (y+top)*scale;
    const anchors = Object.entries(landmarks).map(([id,[a,b]]) => ({
      id, role:role==='holdout'||['nose_tip','chin'].includes(id)?'validation':'fit',
      image_px:[a,b],canvas_px:[tx+a*scale,ty+b*scale],visible:true,
    }));
    locked[view_id] = {view_id, role, yaw_deg, time_ms, reference, camera, render, anchors,
      locked:true, locked_transform:{scale,tx,ty,rotation_rad:0}};
  }
  const path = join(work,'register.json');
  writeFileSync(path, JSON.stringify({mode:'save_calibration',operation_id:'baseline',base_revision:revision,
    project:{schema_version:1,entity_id:courier.entity_id,entity_revision:revision,views:locked}}));
  run('entity','edit',project,'--request',path);
  const request = {op:'calibration_deviation',rep:'solid',action:'turn_live',fitting_mode:false,
    bindings:{chin:{part:'head',anchor:'chin'},nose_tip:{part:'head',anchor:'nose_tip'}}};
  const report = JSON.parse(run('entity','query',project,'--request',JSON.stringify(request)));
  writeFileSync(join(work,'deviation.json'), JSON.stringify(report,null,2));
  assert.equal(report.entity_revision,revision);
  assert.equal(report.views.length,views.length);
  const targets = l5_frozen_targets;
  const failures = [];
  for (const v of report.views) {
    const markers = locked[v.view_id].anchors.filter(a=>a.role==='validation');
    console.log(v.view_id, v.contour_iou?.toFixed(3),
      v.anchor_errors.map(a=>a.anchor_id+' '+a.px_error.toFixed(2)).join(', '));
    if (v.contour_iou == null || v.contour_iou < targets.min_contour_iou) failures.push(v.view_id+' contour');
    for (const {id} of markers) {
      const a = v.anchor_errors.find(a=>a.anchor_id===id);
      if (!a || !(a.px_error<=targets.max_validation_anchor_error_px && a.frame_ratio<=targets.max_validation_anchor_ratio))
        failures.push(v.view_id+' '+id);
    }
  }
  assert.deepEqual(failures, [], 'Unresolved measurements. See '+join(work,'deviation.json'));
}
