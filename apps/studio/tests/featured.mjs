import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { yardRig } from '../scripts/featured/models/night/rail.mjs';
import { sculpture } from '../scripts/featured/models/surface.mjs';
import { railCue } from '../src/features/playground/direction/world.ts';
import { trainAt, rail } from '../src/registries/featured/nightport.ts';
import { morpho } from '../scripts/featured/morpho.mjs';
import { enamel } from '../scripts/featured/nocturne.mjs';
import { actorPhase, chamber, ECLIPSE_SECONDS, wingExposure } from '../src/features/playground/direction/eclipse/timing.ts';
import { createEclipse } from '../src/features/playground/direction/eclipse/index.ts';
import { eclipseField, eclipseFrame } from '../src/features/playground/direction/eclipse/field.ts';

const read = (work, file = 'entity') => JSON.parse(readFileSync(
  new URL('../../../examples/styles/' + work + '/' + file + '.json', import.meta.url)));

test('each coach follows the same elevated track and retracts inside the termini', () => {
  const scene=sculpture('yard','yard',{},rail.duration);
  const {cars}=yardRig(scene);
  const {source}=scene;
  assert.deepEqual(Object.keys(source.params).sort(),['lift','train']);
  assert.equal(source.actions.idle.beats_ms.at(-1),rail.duration);
  for(let i=0;i<rail.cars;i++){
    const {samples}=source.drivers['car_'+i];
    for(const {input,value} of samples){
      const {x,scale}=trainAt(input,i);
      assert.ok(Math.abs(value.translation[0]+source.representations.solid.nodes[cars[i].key].offset[0]-x)<.001);
      assert.ok(Math.abs(value.scale[0]-scale)<.001);
    }
    if(i) assert.equal(trainAt(.5,i-1).x-trainAt(.5,i).x,rail.pitch);
    for(const t of [0,1]) assert.ok(trainAt(t,i).scale<.01);
  }
});

test('the market stays clear while any part of the train is on the elevated track',()=>{
  let crossing=false;
  for(let frame=0;frame<=rail.duration*.06;frame++){
    const {lift,unlock,train}=railCue(frame/60);
    if(lift>0) assert.equal(unlock,1);
    for(let car=0;car<rail.cars;car++){
      if(Math.abs(trainAt(train,car).x)<42+rail.pitch/2){
        assert.equal(lift,1);
        crossing=true;
      }
    }
  }
  assert.ok(crossing);
  assert.deepEqual(railCue(18),{lift:0,unlock:0,train:1});
});

test('the eclipse can be sampled in either direction without advancing a simulation', () => {
  const controls = JSON.parse(readFileSync(new URL('../art/featured/eclipse-tracks.json', import.meta.url)));
  assert.equal(controls.length, 265);
  for (const track of controls) assert.ok(track.length === 7 && track.every(Number.isFinite));
  const rim = chamber(3.6);
  assert.equal(rim.power, 1);
  assert.ok(rim.radius > .17 && rim.radius < .18);
  assert.ok(rim.angle > 0 && chamber(4.43).angle < 0);
  assert.equal(chamber(5.31).radius, 0);
  assert.equal(chamber(5.6).power, 0);
  assert.deepEqual(chamber(3.6), rim);
});

test('immediate pause and seek reuse one intact wing sample for release and gather', () => {
  const commands = [];
  let valid = false;
  const engine = {
    getInspectionMeta: () => ({ actorId: 'wing' }),
    stepDeterministic(dt) { assert.equal(dt, 0); valid = true; },
    getActorPose(id) {
      assert.equal(id, 'wing');
      assert.ok(valid);
      return { ok: true, samples: [{ world: [1, 2, 3] }] };
    },
    sendEffectCommand(cmd) { commands.push(cmd); },
    sendPacket() {},
  };
  const view = { target: [0, 0, 0], yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 10 };
  const active = createEclipse(engine, view, 'interactive');
  valid = false;
  for (const [time, kind] of [[6.48, 'gather'], [2.34, 'release'], [6.48, 'gather']]) {
    active.draw(time);
    assert.ok(commands.at(-1).sample.emitters.some(e => e.kind === kind));
  }
  assert.equal(commands.filter(c => c.op === 'lightField').length, 1);
  assert.deepEqual(commands[0].field.anchors, [[.1, .3]]);
  assert.deepEqual(commands[2], commands.at(-1));
});

test('the native wing release and return stay in time with the eclipse', () => {
  const phase = t => actorPhase(t / ECLIPSE_SECONDS);
  assert.equal(phase(0), 0);
  assert.equal(phase(.59), 0);
  assert.ok(phase(.61) > 0);
  assert.ok(phase(1.92) < .19);
  assert.equal(phase(3.6), 3.6 / ECLIPSE_SECONDS);
  assert.ok(phase(6.5) > .81);
  assert.equal(phase(ECLIPSE_SECONDS), 1);
  assert.equal(wingExposure(0), wingExposure(ECLIPSE_SECONDS));
  assert.equal(wingExposure(3.6), .03);
  const frames = ECLIPSE_SECONDS * 60;
  for (let i = 1; i <= frames; i++) assert.ok(phase(i / 60) >= phase((i - 1) / 60));
});

test('native light samples retain the full release, orbital streams, flash and return on seek', () => {
  const view = { target: [0, 0, 0], yaw_rad: .15, pitch_rad: 0, ortho_height_voxels: 10 };
  const field = eclipseField(view, [{ world: [1, 2, 3] }]);
  assert.deepEqual(field.anchors, [[.1, .3]]);
  assert.equal(field.diffusion.length, 6);
  const at = t => eclipseFrame(t, view, true);
  const rim = at(.42 * 9);
  assert.equal(rim.grade.feather, undefined);
  assert.deepEqual(rim.grade.frameFeather, [.08, 0, .08, 0]);
  const interactive = eclipseFrame(.42 * 9, view, true, 'interactive');
  assert.deepEqual(interactive.grade.feather, [.07, .06, .07, .06]);
  assert.equal(interactive.grade.frameFeather, undefined);
  assert.deepEqual(interactive.sample, rim.sample);
  assert.deepEqual(rim.sample.emitters.map(e => e.kind), ['stars', 'filaments', 'dust', 'rim']);
  assert.equal(rim.sample.emitters[1].count * field.tracks.length, 139125);
  assert.equal(rim.sample.flares.length, 2);
  assert.equal(at(.59 * 9).sample.flares[0].rays.length, 6);
  const release = at(2.2).sample.emitters[1];
  assert.equal(release.kind, 'release');
  assert.equal(release.count * release.samples, 1536);
  const blast = at(.72 * 9).sample.emitters;
  assert.deepEqual(blast.map(e => e.kind), ['stars', 'gather', 'shell', 'streaks', 'fan']);
  assert.equal(blast[3].count * blast[3].samples, 87000);
  assert.deepEqual(at(.42 * 9), rim);
});

test('each sampled wing particle has both poses, with independent loop and eclipse tracks', () => {
  const base = read('particle');
  const original = structuredClone(base);
  const width = 54, height = 24;
  const data = Buffer.alloc(width * height * 4, 216);
  const staged = morpho(base, { width, height, data });
  assert.deepEqual(base, original);
  assert.deepEqual(staged.actions.idle, base.actions.idle);
  const surface = staged.representations.solid;
  for (const side of ['west', 'east']) {
    const points = surface.nodes[side].patches.silk.shape.points;
    assert.equal(Object.keys(points).length, width * height / 18);
    for (const target of ['wave', 'wings']) {
      const { deltas } = surface.morph_targets[side + '_' + target];
      assert.deepEqual(deltas.map(d => d.address.point_id), Object.keys(points));
    }
    assert.deepEqual(staged.drivers['to_' + side + '_wings'].samples.map(s => s.value.value), [1, 0, 0]);
  }
  const { flight, lunar } = staged.actions;
  for (const track of [flight, lunar]) {
    const { west, east } = track.angles_deg;
    assert.deepEqual(east, west.map(v => -v));
    assert.equal(west[0], west.at(-1));
    assert.equal(west.length, track.beats_ms.length);
  }
  assert.ok(flight.looped && !lunar.looped);
  assert.equal(lunar.beats_ms.at(-1), ECLIPSE_SECONDS * 1000);
});

test('the painted model preserves the original study and inspection timing', () => {
  const painting = read('hibit-3d');
  const enamelled = enamel(painting);
  assert.deepEqual(painting, read('hibit-3d'));
  assert.deepEqual(enamelled.actions, painting.actions);
  assert.notDeepEqual(enamelled.representations.solid.nodes.solstice, painting.representations.solid.nodes.solstice);
});
