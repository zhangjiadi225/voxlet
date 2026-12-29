// Rehearse each interactive action on the same skinned model as the film.
// Only the desktop knows screen travel, drag duration and a night's length.
import { join } from 'node:path';
import { uniform } from './uniform.mjs';
import { portrait } from './portrait.mjs';
import { dragon } from './dragon.mjs';
import { save } from './glb.mjs';
import { perform, pose } from './performance.mjs';
import { beat, gate, pulse, fps } from './beats.mjs';
import { smooth, mix, dot, mul, lerp, unit, turn, qmul, tau, sides } from './geometry.mjs';
import { length, sleepDescent } from '../../src/art/visitor/timing.ts';
import { strideAt } from '../../src/art/visitor/pace.ts';

function gait(t, dir, id) {
  const walk = id === 'walk';
  const { phase, speed, remaining } = strideAt(1000 * t, walk);
  const glance = id === 'glance' ? gate(t, 0.94, 1.32, 1.9, 2.32) : 0;
  const side = gate(t, 0, 0.51, walk ? 2.28 : 2.45, walk ? 2.89 : 3.15);
  const heading = mix(30, dir * 87, side);
  const crouch = pulse(t, 0.44, 0.15) + 0.83 * pulse(remaining, 20, 140);
  return perform({
    ...beat(t),
    phase,
    dir,
    speed,
    walk,
    heading,
    glance: dir * glance,
    attention: mix(-24, -15 * dir, side),
    tilt: -4 * (1 - side),
    shoulderYaw: -dir * 13 * side,
    crouch: crouch * (walk ? 0.23 : 1),
    brake: (walk ? 0.22 : 1) * gate(-remaining, -560, -240, -40, 310),
    joy: gate(t, 0.6, 1.08, 2.2, 2.7) * (walk ? 0.47 : 1),
  });
}

function gesture(id, t, p) {
  const b = beat(t);
  const w = gate(p, 0, 0.24, 0.73, 1);
  const wave = Math.sin(t * 4.2);
  b.heading = 29;
  b.turn = b.walkTurn = 0;
  b.attention = -21;
  b.tilt = -7;
  b.arms = {};
  function arm(side, pitch, wide, elbow, twist = 16) {
    b.arms[side] = { pitch, wide, elbow, twist, weight: w };
  }
  switch (id) {
    case 'shy':
    case 'ribbon':
    case 'yawn':
    case 'think':
      arm('R', -32, id === 'ribbon' ? 52 : 18, -112 + 6 * wave, id === 'ribbon' ? 7 : 47);
      b.nod = (id === 'yawn' ? -13 : 12) * w;
      b.tilt -= 10 * w;
      if (id === 'yawn' || id === 'shy') b.blink = w;
      if (id === 'shy') b.heading += 28 * w;
      if (id === 'ribbon') b.attention += w * 17;
      break;
    case 'read':
      b.nod = (16 + 3 * wave) * w;
      b.attention -= (18 + 8 * wave) * w;
      arm('R', -36, 14, -64, 35);
      break;
    case 'lantern':
    case 'blow':
      arm('L', -58, 28, -77, -31);
      b.attention += 32 * w;
      b.nod = (id === 'blow' ? 14 : 6) * w;
      if (id === 'blow') b.blink = gate(p, 0.32, 0.44, 0.54, 0.64);
      break;
    case 'reach':
    case 'stars':
    case 'chase':
      arm('R', id === 'stars' ? -118 : -78, 22 + 7 * wave, -22, 20);
      b.nod = (id === 'stars' ? -26 : -6) * w;
      b.heading -= 42 * w;
      b.attention += 12 * w;
      b.joy = 0.8 * w;
      break;
    case 'jump':
    case 'celebrate':
    case 'stretch':
      arm('R', -145, 51 + wave * 9, -15);
      arm('L', -45, 68, -23);
      b.nod = -17 * w;
      b.joy = w;
      if (id !== 'stretch') {
        b.charge = pulse(p, 0.17, 0.09);
        b.impact = pulse(p, 0.76, 0.09);
        b.lift = 165 * Math.sin(Math.PI * smooth(p, 0.2, 0.72));
      }
      break;
    case 'tail':
      b.heading += w * 42;
      b.attention -= w * 38;
      b.nod = w * 18;
      break;
    case 'pat':
      b.blink = gate(p, 0.06, 0.24, 0.56, 0.75);
      b.joy = w;
      b.tilt -= 13 * w;
      b.nod = 9 * w;
      break;
    case 'rise':
      b.crouch = pulse(p, 0.18, 0.17);
      b.nod = -10 * w;
      break;
    default:
      throw Error('Missing gesture ' + id);
  }
  const frame = perform(b);
  if (id === 'tail') {
    for (let i = 0; i < 13; i++) {
      const part = frame['tail' + i];
      part.rotation = qmul(part.rotation, turn(-w * (i === 0 ? 20 : 5), 6 * w * Math.sin(6 * t - i * 0.4)));
    }
  }
  return frame;
}

function rest(id, t, p) {
  // Sit, settle and stand again, keeping the lamp in the same hand.
  const settle = gate(p, 0, 0.38, 0.72, 1);
  const b = beat(33.87 + settle * 1.76);
  b.t = 33.87 + t;
  b.breath = Math.sin((b.t * tau) / 2.56);
  if (id === 'cuddle') b.sleep = settle * 0.75;
  if (id === 'daydream') b.nod = 16 * settle;
  if (id === 'perch') b.attention = -22 - 21 * settle;
  const frame = perform(b);
  if (id === 'swing' || id === 'perch') {
    for (const s of sides) {
      const calf = frame[s < 0 ? 'calf.R' : 'calf.L'];
      calf.rotation = qmul(calf.rotation, turn(settle * (39 + s * 29 * Math.sin(t * 6))));
    }
  }
  return frame;
}

// Join ambient cycles in bone space, before flattening accessory chains.
function closeLoop(frame, first, weight) {
  for (const [name, bone] of Object.entries(frame)) {
    const start = first[name];
    const q = start.rotation;
    bone.rotation = unit(lerp(bone.rotation, dot(q, bone.rotation) < 0 ? mul(q, -1) : q, weight));
    for (const key of ['translation', 'scale']) {
      if (!bone[key] && !start[key]) continue;
      const neutral = key === 'scale' ? [1, 1, 1] : [0, 0, 0];
      bone[key] = lerp(bone[key] ?? neutral, start[key] ?? neutral, weight);
    }
  }
}

function exportCourier(destination) {
  uniform();
  portrait();
  dragon();
  const frames = [],
    cues = [];
  function add(id, ms, sample, loop = false) {
    const intervals = Math.round((ms * fps) / 1000);
    const start = frames.length;
    cues.push([start / fps, id, id, ms]);
    for (let i = 0; i <= intervals; i++) {
      const p = i / intervals;
      const frame = sample((p * ms) / 1000, p);
      if (loop && p > 0.78) closeLoop(frame, frames[start], smooth(p, 0.78, 1));
      frames.push(frame);
    }
  }
  add(
    'idle',
    5300,
    (t) => {
      if (t < 2.93) return pose(t);
      const b = beat(t);
      b.heading = 29 + 8 * Math.sin(t - 2.93);
      b.turn = b.walkTurn = 0;
      b.tilt = -5 + 8 * Math.sin(t - 2.93);
      b.attention = -22 + 12 * Math.sin(t - 2.93);
      return perform(b);
    },
    true
  );
  for (const [key, attention, nod] of [
    ['left', -66, 0],
    ['right', 11, 0],
    ['up', -30, -26],
    ['down', -30, 22],
  ]) {
    add('look_' + key, 2700, (t) => perform({ ...beat(t), attention, nod, tilt: -3 }), true);
  }
  add('spin', length.spin, (t) => pose(3.2 + t));
  for (const id of ['run', 'glance', 'walk']) {
    for (const dir of sides) add(dir < 0 ? id + '_left' : id, length[id], (t) => gait(t, dir, id));
  }
  add('fly', length.fly, (t) => {
    const b = beat(16.6 + t);
    b.lift -= b.flight * 358;
    return perform(b);
  });
  add('peek', 2800, (t) => {
    const b = beat(24.93 + Math.min(t, 1.44));
    b.t = 24.93 + t;
    b.reach = (93 + 8 * Math.sin(t * 5)) * b.peek;
    b.tilt = -7 + 12 * Math.sin(t * 4);
    return perform(b);
  });
  add(
    'carry',
    2150,
    (t) => perform({ ...beat(30.08 + t * 0.83), carried: 1, lift: 66 + 21 * Math.sin(t * 6.2) }),
    true
  );
  add('drop', 780, (t) => {
    const b = beat(31.97 + t);
    b.lift *= 0.38;
    return perform(b);
  });
  add('sleep', sleepDescent, (t) => pose(33.4 + t));
  add('dream', 5100, (t) => pose(38.05 + t), true);
  add('wake', length.wake, (_, p) => pose(38.07 - p * 4.55));
  for (const id of ['sit', 'cuddle', 'swing', 'perch', 'daydream'])
    add(id, length[id], (t, p) => rest(id, t, p));
  for (const id of [
    'shy',
    'ribbon',
    'yawn',
    'think',
    'read',
    'lantern',
    'blow',
    'reach',
    'stars',
    'chase',
    'jump',
    'celebrate',
    'stretch',
    'tail',
    'rise',
    'pat',
  ]) {
    add(id, id === 'pat' ? 900 : length[id], (t, p) => gesture(id, t, p));
  }
  save(join(destination, 'desktop.glb'), frames, fps, cues);
}

exportCourier(process.argv[2]);
