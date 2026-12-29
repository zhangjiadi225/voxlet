import {
  turn,
  side,
  sides,
  qmul,
  rotate,
  inverse,
  add,
  sub,
  mix,
  smooth,
  bones,
  tau,
  rad,
} from './geometry.mjs';
import { waist, leg } from './stride.mjs';
import { beat, gate, ease } from './beats.mjs';

// Local joint controls use the same neutral pose and volumes at every cue.
// The two hands never swap sides. The left one carries the lamp throughout.
export function pose(t) {
  return perform(beat(t));
}

export function perform(b) {
  const { t } = b;
  const {
    speed: pace,
    phase,
    heading,
    charge,
    impact,
    turn: orbit,
    spread,
    wind,
    flap,
    flight,
    peek,
    carried,
    sit,
    sleep,
    brake,
    crouch,
    shift,
    breath,
    glance,
    walkTurn,
  } = b;
  const speed = b.walk ? pace * 0.44 : pace;
  const p = phase * tau,
    gait = Math.cos(p - 0.02) * speed;
  const air = flight + carried;
  const ride = carried * Math.sin(6.2 * (t - 29.55));
  const out = {};
  const set = (name, rotation, translation, scale) => {
    out[name] = { rotation, translation, scale };
  };
  const orientation = (name) => {
    const parent = bones.get(name).parent;
    const local = out[name]?.rotation ?? turn();
    return parent ? qmul(orientation(parent), local) : local;
  };
  const point = (name) => {
    const { parent, offset } = bones.get(name);
    const local = add(offset, out[name]?.translation ?? [0, 0, 0]);
    return parent ? add(point(parent), rotate(orientation(parent), local)) : local;
  };
  const pos = waist(b);
  set('root', turn(0, heading), [0, b.lift, 0]);
  set('hips', turn(), sub(pos, [0, 505, 0]));
  for (const s of sides) leg(b, s, pos, set);
  const follow = walkTurn * Math.sin(orbit * rad * 4);
  const lean =
    3 +
    speed * 16 +
    charge * 27 +
    impact * 23 +
    flight * (20 + 4 * Math.sin(flap)) -
    carried * 8 +
    crouch * 11 -
    brake * 24 +
    sit * 3 +
    sleep * 17 +
    breath * 1.3;
  const swivel = (b.shoulderYaw ?? 0) - gait * 12 - glance * 26 + walkTurn * 14 + shift * 6 - 12 * sleep;
  const roll = -shift * 4 + peek * 71 - ride * 14 + flight * 7 * Math.cos(flap / 2) + follow * 4 + sleep * 8;
  const torso = turn(lean, swivel, roll);
  set('chest', torso);
  const attention =
    b.attention ??
    ease(t, [
      [0, -8],
      [0.87, -7],
      [1.4, -28],
      [2.64, -30],
      [3.06, -15],
      [3.77, 17],
      [4.97, 0],
      [6.85, 10],
      [7.64, -7],
      [8.6, -10],
      [8.98, 14],
      [9.5, -4],
      [11.46, -5],
      [12.4, -35],
      [12.85, -33],
      [13.25, -7],
      [16.02, -3],
      [16.61, -27],
      [17.8, 1],
      [19, -4],
      [19.72, -19],
      [20.56, -28],
      [21.67, 4],
      [22.31, -18],
      [23.17, 2],
      [24.64, 0],
      [25.44, 6],
      [25.87, 14],
      [26.37, -21],
      [26.88, 0],
      [28.39, 11],
      [29.12, -12],
      [32.32, -16],
      [33.38, -27],
      [34.1, -26],
      [35.05, -8],
      [36.28, -25],
      [38.4, -7],
    ]);
  const nod =
    (b.nod ?? 0) +
    gate(t, 1.45, 1.68, 1.78, 2.12) * 7 -
    14 * gate(t, 16.78, 17.19, 17.94, 18.8) -
    12 * gate(t, 28.65, 29.29, 29.8, 30.44) +
    impact * 12;
  const tilt =
    b.tilt ??
    ease(t, [
      [0, -12],
      [1.29, -8],
      [1.85, 8],
      [2.43, 7],
      [3.48, 0],
      [11, 0],
      [12.37, -7],
      [13.38, 0],
      [18.48, 0],
      [19.64, -10],
      [21.08, 3],
      [24.73, 0],
      [25.72, -5],
      [26.21, 10],
      [27.12, 0],
      [29.28, -13],
      [30.7, 3],
      [32.89, -7],
      [35.7, -5],
      [38.4, 7],
    ]);
  // Solve gaze relative to the chest so an alert turn does not roll the face
  // onto its side. At rest, breathing still reaches the chin.
  const face = turn(
    2 +
      nod +
      lean * 0.27 -
      9 * speed * (1 - Math.abs(glance)) +
      sleep * 13 +
      sit * 4 +
      gait * 2 -
      breath * 1.3,
    attention - 79 * glance - 14 * speed * (1 - Math.abs(glance)) * b.dir + walkTurn * 15 + gait * 3,
    tilt + roll * 0.37 + peek * 12 + glance * 10 + ride * 9
  );
  set('head', qmul(inverse(torso), face));
  const blink = Math.max(
    b.blink ?? 0,
    sleep,
    ...[
      0.84, 2.81, 4.4, 7.57, 8.88, 12.12, 14.12, 15.79, 17.45, 19.36, 21.86, 23.06, 25.89, 26.04, 29.59,
      31.26, 32.41, 33.17, 34.94, 35.83,
    ].map((at) => gate(t, at - 0.082, at, at + 0.044, at + 0.132))
  );
  const joy = Math.max(
    b.joy ?? 0,
    gate(t, 1.49, 1.76, 2.48, 2.94) * 0.68,
    gate(t, 9.23, 9.67, 11.52, 11.85),
    gate(t, 14.29, 14.6, 15.32, 15.62) * 0.82,
    gate(t, 17.53, 17.96, 20.96, 21.5),
    gate(t, 25.54, 25.86, 26.22, 26.49) * 0.7
  );
  set('smile', turn(), [0, 0, -9 * (1 - smooth(joy, 0, 0.4))], [0.8 + joy * 0.2, 0.035 + 0.965 * joy, 1]);
  set('lids', turn(), [0, 0, -8 * blink ** 6], [1, 1 - blink * 0.97, 1]);
  for (const s of sides) {
    const id = side(s),
      lamp = s === 1;
    const stride = -s * Math.cos(p - 0.48);
    let shoulder = mix(lamp ? 7 : 16, 23 + stride * 54, speed) - lean;
    let wide = mix(lamp ? 24 : 26, 13 + 6 * Math.sin(p + s), speed);
    let elbow = mix(lamp ? -80 : -84, -64 + stride * 36, speed);
    let twist = mix(lamp ? 17 : 39, s * 8, speed);
    shoulder += charge * 46 - wind * 20 + flight * 17 + impact * 36 + crouch * 19;
    wide += charge * 17 + wind * 35 + flight * (9 + 14 * Math.sin(flap - 0.5)) + impact * 20;
    elbow += wind * 33 + carried * 48;
    shoulder = mix(shoulder, 12 + 23 * Math.cos(t * 5 + s), carried);
    wide += carried * (22 + 12 * Math.cos(t * 6 + s));
    if (!lamp) {
      shoulder += peek * 26;
      elbow += peek * 36;
      wide -= peek * 17;
      shoulder -= gate(t, 1.06, 1.6, 2.1, 2.9) * 9;
    }
    shoulder = mix(shoulder, lamp ? -20 : -42 - sleep * 39, sit);
    elbow = mix(elbow, lamp ? -70 : -79 - sleep * 7, sit);
    twist = mix(twist, lamp ? 27 : 51 + sleep * 15, sit);
    wide = mix(wide, lamp ? 58 : 33 - sleep * 23, sit);
    const arm = b.arms?.[id];
    if (arm) {
      shoulder = mix(shoulder, arm.pitch, arm.weight);
      wide = mix(wide, arm.wide, arm.weight);
      elbow = mix(elbow, arm.elbow, arm.weight);
      twist = mix(twist, arm.twist, arm.weight);
    }
    set('arm.' + id, turn(shoulder, 0, s * wide));
    set('forearm.' + id, turn(elbow, twist, -s * 9));
    set('hand.' + id, turn(lamp ? 12 : 15, 0, -s * 4));
    // A delayed wave down each braid reacts to gaze, gravity and acceleration.
    for (let i = 0; i <= 8; i++) {
      const delay = i * 0.36;
      const bounce = Math.sin(p * 2 - delay) * speed;
      const sweep = Math.sin(t * 3.8 - delay + s);
      const pitch =
        i === 0
          ? 13 + speed * 49 + wind * 14 - glance * 17 + charge * 17 + carried * 17 - lean * 0.3
          : -0.95 + 2.2 * sweep + speed * 3.5 * Math.sin(p - delay) + wind * 3 * Math.cos(flap - delay);
      const sway =
        i === 0
          ? s * (10 + 6 * breath + 9 * air - 12 * sleep) - roll * 0.55 + gait * 5 + peek * 29
          : s * (1.4 * sweep + 1.6 * bounce);
      set('plait.' + id + i, turn(pitch + 2 * bounce, 0, sway));
    }
    const f = spread,
      wingBeat = wind * Math.sin(flap);
    const bank = flight * s * 10 * Math.sin(2 * t);
    const wing = turn(-6 + wind * 14, s * mix(24, 7, f), s * (mix(-46, 2, f) + wingBeat * 25 + bank));
    const span = mix(0.41, 1, f);
    set('wing.' + id, wing, undefined, [span, span, span]);
    set('fan.' + id, turn(0, s * mix(22, 6, f), s * (mix(-62, -4, f) + wind * Math.sin(flap - 0.83) * 20)));
    set('tip.' + id, turn(0, s * mix(15, 4, f), s * (mix(-31, -6, f) + wind * Math.sin(flap - 1.33) * 12)));
    for (let i = 0; i < (lamp ? 10 : 8); i++) {
      const wave = Math.sin(t * 4.4 - i * 0.62 + s);
      const stream = speed + wind;
      const pitch = i === 0 ? mix(-32 + wave * 8, -3, stream) - lean * 0.55 : wave * (5 + 2 * stream) - 1;
      const yaw = i === 0 ? mix(s * mix(37, 8, stream), -49, peek) : 2.5 * Math.cos(t * 3.4 - i * 0.42);
      set('scarf.' + id + i, turn(pitch, yaw, i === 0 ? s * 22 : wave * 4));
    }
  }
  const localGravity = qmul(inverse(orientation('hand.L')), turn(0, heading));
  const swing =
    -speed * 31 * Math.cos(p - 0.4) +
    wind * 17 +
    carried * 13 * Math.sin(t * 6.2) -
    18 * brake +
    3 * Math.sin(t * 3.3);
  set('lamp', qmul(localGravity, turn(swing, -12, ride * 13 + speed * 4)));
  const bottom = add(point('lamp'), rotate(orientation('lamp'), [0, -211, 0]));
  if (bottom[1] < 4) {
    // Move the wrist and everything it holds together when the lamp lands.
    out['hand.L'].translation = rotate(inverse(orientation('forearm.L')), [0, 4 - bottom[1], 0]);
  }
  set(
    'satchel',
    turn(
      speed * 14 * Math.sin(p - 0.72) + wind * 14 - sleep * 28,
      -6,
      6 + speed * 8 * Math.sin(2 * p + 0.6) - sit * 25
    ),
    [0, 42 * sit, 0]
  );
  for (let i = 0; i < 13; i++) {
    const w = Math.sin(t * 2.3 - i * 0.36);
    const unwind = speed + wind;
    const idleYaw = i === 0 ? 24 + 10 * w : 12 + 2.3 * w;
    const restPitch = i === 0 ? 6 + 5 * breath : -8 + 1.8 * w;
    const runPitch = i === 0 ? 9 + 5 * Math.sin(p) : 2.1 * Math.sin(2 * p - i * 0.49) - 2.7;
    const liftPitch = i === 0 ? -31 : 2.7 + 2.8 * Math.cos(flap - i * 0.47);
    const angle = mix(mix(restPitch, runPitch, speed), liftPitch, wind);
    const yaw =
      mix(mix(idleYaw, i === 0 ? -32 : -12, peek), 3.3 * Math.sin(t * 5.2 - i * 0.43), unwind) +
      walkTurn * (i === 0 ? 24 : 2);
    set(
      'tail' + i,
      turn(
        mix(angle, i === 0 ? 0 : 0.2 + 0.8 * w, sit),
        mix(yaw, i === 0 ? 30 : 15.4, sit) + carried * 3 * Math.sin(t * 7 - i * 0.44)
      )
    );
  }
  return out;
}
