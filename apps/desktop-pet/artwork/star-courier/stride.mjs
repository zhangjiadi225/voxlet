import { clamp, turn, qmul, inverse, mix, smooth, rad, side, tau } from './geometry.mjs';
import { stride } from './beats.mjs';

// Cubic Hermite samples retain toe-off and landing velocity, including
// both ends of the 31% stance interval used by the website runner.
function curve(t, keys) {
  let i = 1;
  while (i < keys.length - 1 && keys[i][0] < t) i++;
  const [a, x, s] = keys[i - 1],
    [b, y, u] = keys[i],
    f = clamp((t - a) / (b - a));
  return mix(x, y, smooth(f)) + (b - a) * f * (1 - f) * (s * (1 - f) - u * f);
}
const arc = [
  [0.31, -135, -stride],
  [0.436, -310, 0],
  [0.565, -222, 812],
  [0.72, -38, 1780],
  [0.81, 121, 1585],
  [0.907, 218, 0],
  [1, 144, -stride],
];
const clearance = [
  [0.31, 0, 0],
  [0.402, 126, 1500],
  [0.503, 196, 0],
  [0.57, 181, -310],
  [0.72, 132, -328],
  [0.83, 105, -410],
  [0.92, 72, -696],
  [1, 0, 0],
];
const toe = [
  [0, 0, 0],
  [0.165, 0, 0],
  [0.31, 30, 375],
  [0.451, 89, 0],
  [0.585, 71, -332],
  [0.74, 18, -394],
  [0.817, -9, -159],
  [0.905, -18, 0],
  [1, 0, 0],
];
const rise = [
  [0, 472, 385],
  [0.132, 497, 0],
  [0.25, 473, -426],
  [0.403, 429, 0],
  [0.5, 472, 385],
];

export function waist(b) {
  const { t, phase, speed, crouch, impact, charge, sit, sleep, peek, shift, breath, walkTurn, carried } = b;
  const rest = 497 + breath * 1.8 - 7 * walkTurn * Math.sin((tau * b.turn) / 90) ** 2;
  const y =
    mix(rest, b.walk ? 474 + 8 * Math.sin(phase * tau * 2) : curve(phase % 0.5, rise), speed) -
    crouch * 51 -
    impact * 74 -
    charge * 92 -
    peek * 37;
  const ySit = 112 + Math.sin(Math.PI * sit) * 30 + breath * 1.8 - 7 * sleep;
  return [
    mix(shift * 23, 0, speed + sit + carried) - (b.reach ?? 0),
    mix(y, ySit, sit),
    -32 * charge - 6 * impact - 23 * sit,
  ];
}

function legTarget(b, s, waist) {
  const { t, phase, speed, peek, walkTurn, flight, carried, sit, sleep, charge, impact } = b;
  const p = (phase + (s === -1 ? 0 : 0.5)) % 1;
  const phi = b.turn / 90 + (s < 0 ? 0 : 0.5);
  const step = Math.max(0, Math.sin(tau * phi)) * walkTurn;
  let y = step * 41,
    z = -s * 37;
  let x = s * (94 - 64) - waist[0],
    pitch = step * 15,
    yaw = s * 14;
  if (walkTurn) {
    // During support, the sole keeps a fixed yaw and position in world
    // space. Each airborne half-step advances the anchor by 90 degrees.
    const f = phi % 1;
    const delta = (-0.25 + smooth(f, 0, 0.5) - f) * 90 * walkTurn;
    const c = Math.cos(delta * rad),
      a = Math.sin(delta * rad);
    x += 94 * s * (c - 1) + z * a;
    z = z * c - 94 * s * a;
    yaw += delta;
  }
  if (speed > 0) {
    const roll = curve(p, toe);
    const walking = b.walk;
    // Keep the planted boot at a constant world Z as the pelvis passes.
    const dz = walking
      ? 130 * (1 - 4 * p + 4 * smooth(p, 0.5, 1))
      : p < 0.31
        ? (0.16 - p) * stride
        : curve(p, arc);
    const lift = walking
      ? 52 * Math.sin(Math.PI * smooth(p, 0.5, 1)) ** 2
      : p <= 0.31
        ? 0
        : curve(p, clearance);
    pitch = mix(pitch, walking ? lift * 0.32 : roll, speed);
    yaw = mix(yaw, s * 2, speed);
    z = mix(z, dz - (walking ? 0 : (1 - smooth(p, 0.31, 0.48)) * 75 * Math.sin(roll * rad)), speed);
    y = mix(y, lift, speed);
    x = mix(x, -s * 15, speed);
  }
  const wave = Math.sin(b.flap - 0.6 + s * 0.59);
  const kick = flight + carried;
  z = mix(z, flight > 0 ? -122 + s * 112 + wave * 42 : -36 + Math.sin(t * 7 + s) * 92, kick);
  y = mix(y, flight > 0 ? 72 + wave * 26 - s * 48 : 14 + 16 * Math.sin(t * 7 + s), kick);
  pitch = mix(pitch, flight > 0 ? 42 - s * 16 : 29 + 11 * Math.sin(t * 6 + s), kick);
  x += s * (peek * 14 + charge * 12 + impact * 12 + carried * 11);
  const sitReach = mix(341, 242, sleep) + (s < 0 ? 20 : -24);
  const restFoot = 37 * Math.sin(sit * Math.PI);
  z = mix(z, sitReach, smooth(sit, 0, 0.98));
  pitch = mix(pitch, -27 + sleep * 17, sit);
  yaw = mix(yaw, s * (15 + sleep * 6), sit);
  x = mix(x, s * (57 - 43 * sleep), sit);
  // Sole support is the lowest of heel, toe and toe cap in the flexed shoe.
  const sin = Math.sin(pitch * rad),
    cos = Math.cos(pitch * rad);
  const ankle = Math.max(75 * cos - 46 * sin, 75 * cos + 109 * sin, 51 * cos + 114 * sin);
  const drop = waist[1] - ankle - y - restFoot;
  return { z: z - waist[2], x, drop, pitch, yaw };
}

export function leg(b, s, pos, set) {
  const { x, z, drop, pitch, yaw } = legTarget(b, s, pos);
  const id = side(s),
    a = 214,
    c = 216;
  const d = Math.min(a + c, Math.hypot(x, z, drop));
  const alpha = Math.acos(clamp((a * a + d * d - c * c) / (2 * a * d), -1, 1));
  const bend = Math.acos(clamp((d * d - a * a - c * c) / (2 * a * c), -1, 1));
  // Aim the bend plane along the projected foot. Rotate the knee in its
  // own plane, then cancel both links before applying the boot roll.
  const spread = mix(Math.atan2(x, z), 0, 1 - b.sit);
  const yawLeg = spread / rad;
  const planarX = x * Math.cos(spread) - z * Math.sin(spread);
  const planarZ = x * Math.sin(spread) + z * Math.cos(spread);
  const tilt = Math.atan2(planarX, Math.max(10, drop));
  const toward = Math.atan2(planarZ, Math.hypot(planarX, drop) * (drop < 0 ? -1 : 1));
  const upper = qmul(turn(0, yawLeg, tilt / rad), turn(-(toward + alpha) / rad));
  const knee = turn(bend / rad);
  set('thigh.' + id, upper);
  set('calf.' + id, knee);
  set('boot.' + id, qmul(inverse(qmul(upper, knee)), turn(pitch, yaw)));
}
