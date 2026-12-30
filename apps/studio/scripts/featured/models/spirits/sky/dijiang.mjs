import {sweep, loft, trs, bead, tau, tint} from '../../surface.mjs';

const clamp = (v, a = 0, b = 1) => (v < a ? a : v > b ? b : v);
const mixHex = (a, b, t) => {
  const u = clamp(t), p = parseInt(a, 16), q = parseInt(b, 16);
  const c = s => Math.round(((p >> s) & 255) * (1 - u) + ((q >> s) & 255) * u).toString(16).padStart(2, '0');
  return c(16) + c(8) + c(0);
};
const ax = (x, y, z) => {
  const l = Math.hypot(x, y, z) || 1;
  return [x / l, y / l, z / l];
};
const ringXZ = (cx, cy, cz, r, n, r1, r2, mod) => {
  const pts = [];
  for (let i = 0; i <= n; i++) {
    const a = (i / n) * tau;
    const m = mod ? mod(a) : 1;
    pts.push([cx + Math.cos(a) * r * m, cy, cz + Math.sin(a) * r * m, r1, r2]);
  }
  return pts;
};

const HIDE = 0.009;
const AX_X = [1, 0, 0];
const AX_Y = [0, 1, 0];
const AX_Z = [0, 0, 1];

const goldColor = ([x, y, z], t) => {
  const hi = 0.90 + 0.16 * Math.sin(t * 9 + x * 4 - y * 3);
  return tint(mixHex('c98b1e', 'ffe07d', clamp(0.28 + 0.55 * (1 - t) + 0.18 * Math.sin(z * 6))), hi);
};
const bronzeColor = ([x, y, z], t) => {
  const sheen = 0.86 + 0.20 * Math.cos(x * 5 + z * 5 - y * 4);
  return tint(mixHex('8f5d14', 'f5c852', clamp(0.35 + 0.48 * Math.sin(t * Math.PI) + (y < 0 ? 0.14 : -0.08))), sheen);
};
const jadeColor = ([x, y, z], t) => {
  const glow = 0.92 + 0.14 * Math.sin(x * 8 + z * 7);
  return tint(mixHex('4d997d', 'b4ebd0', clamp(0.32 + 0.45 * Math.sin(t * Math.PI) + (y < 0 ? 0.15 : 0))), glow);
};
const featherColor = ([x, y, z], t) => {
  const quill = Math.abs(Math.sin(t * 14 + z * 5)) * 0.08;
  const base = t < 0.72 ? mixHex('d99824', 'ffe585', t / 0.72) : mixHex('ffe585', 'cf3319', (t - 0.72) / 0.28);
  return tint(base, 0.92 + quill + (y < 0 ? 0.06 : -0.06));
};
const auraColor = ([x, y, z], t) => {
  const flick = 0.96 + 0.14 * Math.sin(t * 18 + z * 4);
  const c = t < 0.55 ? mixHex('c41c0c', 'ff5a17', t / 0.55) : mixHex('ff5a17', 'ffe46b', (t - 0.55) / 0.45);
  return tint(c, flick);
};
const babyFurColor = ([x, y, z], t) => {
  const tuft = 0.94 + 0.08 * Math.sin(z * 17 + Math.abs(x) * 7);
  const faceMask = y < -0.32 && z > 1.15 && z < 1.88 ? clamp((-y - 0.32) * 1.6) * (1 - Math.abs(z - 1.50) / 0.42) : 0;
  let c = t < 0.42 ? mixHex('e8522e', 'ff8c42', t / 0.42) : mixHex('ff8c42', 'f5541d', (t - 0.42) / 0.58);
  if (faceMask > 0) c = mixHex(c, 'ffd4a8', clamp(faceMask * 0.72));
  return tint(c, tuft + (y < -0.2 ? 0.05 : -0.04));
};

function addJadeDisc(j, cx, cy, cz, r, sp) {
  sweep(j, ringXZ(cx, cy, cz, r, 16, r * 0.34, r * 0.16), jadeColor, sp, AX_Y);
  sweep(j, ringXZ(cx, cy - 0.015, cz, r * 1.16, 16, r * 0.11, r * 0.09), bronzeColor, sp * 1.05, AX_Y);
  sweep(j, ringXZ(cx, cy - 0.02, cz, r * 0.58, 12, r * 0.09, r * 0.08), goldColor, sp * 1.05, AX_Y);
  bead(j, [cx, cy - 0.045, cz], r * 0.28, '32dfd1', 0.55);
}

function buildReliquaryWing(j, side, upper) {
  const s = side;
  const span = upper ? 2.15 : 1.55;
  const lift = upper ? 1.55 : -0.52;
  const sparPts = upper
    ? [
        [0, 0, 0, 0.14, 0.09],
        [s * 0.55, -0.06, 0.42, 0.15, 0.09],
        [s * 1.25, 0.04, 0.98, 0.13, 0.08],
        [s * 1.88, 0.18, 1.38, 0.10, 0.06],
        [s * 2.38, 0.28, 1.56, 0.05, 0.03]
      ]
    : [
        [0, 0, 0, 0.11, 0.07],
        [s * 0.52, 0.02, -0.08, 0.11, 0.07],
        [s * 1.12, 0.12, -0.28, 0.09, 0.055],
        [s * 1.68, 0.24, -0.54, 0.05, 0.03]
      ];
  sweep(j, sparPts, bronzeColor, 0.068, AX_Y);

  const archPts = upper
    ? [
        [s * 0.12, 0.04, -0.28, 0.12, 0.05],
        [s * 0.68, 0.04, 0.02, 0.16, 0.055],
        [s * 1.28, 0.12, 0.48, 0.14, 0.05],
        [s * 1.78, 0.22, 0.86, 0.09, 0.04]
      ]
    : [
        [s * 0.10, 0.06, -0.24, 0.10, 0.045],
        [s * 0.62, 0.10, -0.34, 0.12, 0.045],
        [s * 1.15, 0.18, -0.56, 0.08, 0.038]
      ];
  sweep(j, archPts, ([x, y, z], t) => tint(mixHex('a62112', 'd93b1e', t), 0.94 + 0.1 * Math.cos(x * 6)), 0.072, AX_Y);

  const ribs = upper ? 4 : 3;
  for (let i = 0; i < ribs; i++) {
    const u = (i + 0.5) / ribs;
    const rx = s * (0.36 + u * (span * 0.68));
    const rz = upper ? -0.05 + u * 1.02 : -0.18 - u * 0.34;
    const ry = 0.04 + u * 0.16;
    j.box([rx, ry, rz], [0.065, 0.075, upper ? 0.46 : 0.30], 'e5b038', 0.065, 0, s * (upper ? -26 : 22));
    bead(j, [rx, ry - 0.055, rz + (upper ? 0.18 : 0.08)], upper ? 0.055 : 0.044, '34e0d2', 0.48);
  }

  if (upper) addJadeDisc(j, s * 0.46, -0.15, 0.20, 0.21, 0.044);

  const primCount = upper ? 7 : 6;
  for (let i = 0; i < primCount; i++) {
    const u = i / (primCount - 1);
    const bx = s * (0.32 + u * (upper ? 1.56 : 1.08));
    const bz = upper ? -0.16 + u * 1.38 : -0.18 - u * 0.36;
    const by = 0.11 + u * 0.14;
    const len = upper ? 0.98 + Math.sin(u * Math.PI * 0.78 + 0.25) * 0.88 : 0.86 + Math.sin(u * Math.PI * 0.8 + 0.2) * 0.52;
    const ang = upper ? -0.34 + u * 0.92 : -0.82 + u * 0.54;
    const dx = s * Math.cos(ang), dz = Math.sin(ang);
    const w = upper ? 0.135 : 0.115;
    sweep(j, [
      [bx, by, bz, w * 0.55, 0.032],
      [bx + dx * len * 0.38, by + 0.05, bz + dz * len * 0.38 + (upper ? 0.04 : -0.02), w, 0.030],
      [bx + dx * len * 0.78, by + 0.10, bz + dz * len * 0.78, w * 0.78, 0.024],
      [bx + dx * len, by + 0.14, bz + dz * len + (upper ? 0.03 : -0.04), 0.018, 0.014]
    ], featherColor, upper ? 0.066 : 0.065, AX_Y);
  }

  const covCount = upper ? 6 : 5;
  for (let i = 0; i < covCount; i++) {
    const u = i / (covCount - 1);
    const bx = s * (0.24 + u * (upper ? 1.24 : 0.86));
    const bz = upper ? -0.06 + u * 1.06 : -0.10 - u * 0.28;
    const by = 0.02 + u * 0.10;
    const len = upper ? 0.68 + u * 0.44 : 0.56 + u * 0.28;
    const ang = upper ? -0.38 + u * 0.88 : -0.78 + u * 0.48;
    const dx = s * Math.cos(ang), dz = Math.sin(ang);
    sweep(j, [
      [bx, by, bz, 0.08, 0.028],
      [bx + dx * len * 0.48, by + 0.02, bz + dz * len * 0.48, 0.115, 0.026],
      [bx + dx * len, by + 0.05, bz + dz * len, 0.020, 0.014]
    ], ([x, y, z], t) => tint(mixHex('c23318', 'f5c852', clamp(t * 1.15)), 0.96), upper ? 0.060 : 0.058, AX_Y);
  }

  if (upper) {
    for (let i = 0; i < 5; i++) {
      const u = i / 4;
      const bx = s * (0.18 + u * 0.82), bz = 0.06 + u * 0.62, by = -0.04 + u * 0.04;
      const dx = s * Math.cos(-0.22 + u * 0.72), dz = Math.sin(-0.22 + u * 0.72);
      sweep(j, [
        [bx, by, bz, 0.065, 0.025],
        [bx + dx * 0.28, by - 0.01, bz + dz * 0.28, 0.095, 0.024],
        [bx + dx * 0.50, by + 0.02, bz + dz * 0.50, 0.022, 0.015]
      ], goldColor, 0.052, AX_Y);
    }
  }
}

function buildClawedFoot(j, side, cfg) {
  const s = side, {ax: tx, ay: ty, az: tz} = cfg;
  sweep(j, [
    [0, 0, 0, 0.12, 0.11],
    [tx * 0.45 + s * 0.08, ty * 0.35 + 0.06, tz * 0.34, 0.105, 0.095],
    [tx * 0.72, ty * 0.68 + 0.10, tz * 0.68, 0.075, 0.072],
    [tx, ty, tz, 0.068, 0.068]
  ], ([x, y, z], t) => tint(t > 0.22 && t < 0.44 ? mixHex('c43118', 'f0b83a', Math.abs(t - 0.33) * 9) : mixHex('b87d1a', 'ffe282', t), 0.96), 0.052, AX_Y);

  const cuff = [];
  for (let i = 0; i <= 12; i++) {
    const a = (i / 12) * tau;
    cuff.push([tx + Math.cos(a) * 0.09, ty + Math.sin(a) * 0.09, tz + 0.05, 0.032, 0.044]);
  }
  sweep(j, cuff, bronzeColor, 0.042, AX_Z);
  j.dot([tx, ty - 0.10, tz + 0.05], ax(0, -1, 0), 0.036, '36e2d4');

  const yaws = [s * -0.42, 0, s * 0.44];
  for (let i = 0; i < 3; i++) {
    const yw = yaws[i], fx = Math.sin(yw), fy = -Math.cos(yw);
    const ref = [Math.cos(yw), Math.sin(yw), 0];
    const len = i === 1 ? 0.38 : 0.32;
    sweep(j, [
      [tx, ty - 0.02, tz - 0.01, 0.044, 0.042],
      [tx + fx * len * 0.42, ty + fy * len * 0.42, tz - 0.06, 0.034, 0.034],
      [tx + fx * len * 0.78, ty + fy * len * 0.78, tz - 0.14, 0.022, 0.024],
      [tx + fx * len, ty + fy * len, tz - 0.18, 0.010, 0.010]
    ], ([x, y, z], t) => tint(mixHex('d99622', 'fff0ba', t), 0.98), 0.040, ref);
  }
  sweep(j, [
    [tx, ty + 0.02, tz - 0.01, 0.038, 0.036],
    [tx, ty + 0.14, tz - 0.07, 0.024, 0.024],
    [tx, ty + 0.22, tz - 0.14, 0.010, 0.010]
  ], goldColor, 0.042, AX_X);
}

export function dijiang(scene, pet, index) {
  const id = pet.id;
  const yaw = pet.yaw ?? 8;
  const root = scene.joint(id, 'shore', pet.at);
  root.drive(id, [[0, trs([0, 0, 0], 1, yaw)], [1, trs([0, 0, 0], 1, yaw)]]);
  bead(root, [0, 0, 1.25], 0.025, 'ffd052', 0.6);

  const by0 = -0.78, bz0 = 1.48;
  // Draw the chick up into the mask. Its cheeks and eyes keep the same
  // anchor as the mask until the bronze face fully covers the soft plumage.
  // t, face y/z, chick width/height, torso, mask, and flame envelope
  const phases = [
    [0, by0, bz0, 1, 1, HIDE, HIDE, HIDE],
    [.14, by0 * 1.04, bz0 * .92, 1.04, .92, HIDE, HIDE, HIDE],
    [.21, by0 * 1.06, bz0 * .88, 1.06, .88, HIDE, HIDE, .26],
    [.31, -.73, 1.46, .922, .948, .185, HIDE, .42],
    [.36, -.54, 1.57, .746, .789, .312, .088, .536],
    [.375, -.486, 1.601, .661, .709, .365, .342, .569],
    [.384, -.432, 1.62, .55, .593, .398, .513, .594],
    [.394, -.386, 1.64, .396, .437, .426, .618, .62],
    [.433, -.269, 1.73, .136, .233, .501, .688, .688],
    [.48, -.233, 1.833, HIDE, HIDE, .559, .658, .718],
    [.52, -.257, 2.004, HIDE, HIDE, .618, .686, .769],
    [.72, -.385, 2.87, HIDE, HIDE, .898, .918, 1],
    [.85, -.437, 3.303, HIDE, HIDE, 1.04, 1.04, 1.056],
    [1, -.42, 3.08, HIDE, HIDE, 1, 1, 1],
  ].map(([t,y,z,sx,sz,body,mask,fire])=>({t,y,z,sx,sz,body,mask,fire}));
  const head = scene.joint(`${id}_head`, root.key);
  head.drive(id, phases.map(({t,y,z})=>[t, trs([0,y,z])]));
  bead(head, [0, 0.14, 0], 0.024, 'e84522');

  const babyPose = t => {
    const u = t % 1;
    const w = Math.sin(tau * 4 * u);
    const hop = Math.pow(Math.max(0, w), 0.72) * 0.24;
    const sq = w < 0 ? w * 0.09 : hop * 0.32;
    const sx = 1 - sq * 0.45, sz = 1 + sq * 0.65;
    const spin = Math.sin(tau * 2 * u) * 28;
    const sway = Math.sin(tau * 2 * u) * 0.10;
    return {hop, sx, sz, spin, sway};
  };

  const babyDrive = phases.map(({t,y,z,sx,sz})=>[
    t, trs([0, y - by0*sx, z - bz0*sz], [sx,sx,sz]),
  ]);

  // Baby Face under dijiang_head
  const bfaceE = scene.joint(`${id}_bface_e`, head.key, [0, 0, 0]);
  bfaceE.drive(id, phases.map(({t,sx,sz,mask})=>{
    const visible = clamp((.529-mask)/.378);
    const width = Math.max(HIDE, sx*visible), height = Math.max(HIDE, sz*visible);
    return [t, trs([0,.139*(1-visible),0], [width,width,height])];
  }));
  bead(bfaceE, [0, 0.12, 0], 0.022, 'ff964f');

  const bfaceA = scene.joint(`${id}_bface_a`, bfaceE.key, [0, 0, 0]);
  bfaceA.animate(80, t => {
    const {hop, sx, sz, spin, sway} = babyPose(t);
    const r = spin * Math.PI / 180, c = Math.cos(r), s = Math.sin(r);
    return trs([sway - by0 * sx * s, by0 * (sx * c - 1), hop + bz0 * (sz - 1)], [sx, sx, sz], spin);
  });
  for (const s of [-1, 1]) {
    sweep(bfaceA, [
      [s * 0.12, 0.02, -0.14, 0.07, 0.055],
      [s * 0.30, -0.045, -0.10, 0.12, 0.075],
      [s * 0.46, 0.05, -0.05, 0.08, 0.05]
    ], ([x, y, z], t) => tint(mixHex('ffd8b0', 'ff966e', t * 0.65), 1.02), 0.042, AX_Z);
    sweep(bfaceA, [
      [s * 0.08, 0.01, 0.15, 0.045, 0.03],
      [s * 0.22, -0.01, 0.18, 0.055, 0.035],
      [s * 0.34, 0.04, 0.13, 0.035, 0.025]
    ], 'ffb66e', 0.044, AX_Z);
    bfaceA.dot([s * 0.185, -0.038, 0.038], ax(s * 0.15, -1, 0.05), 0.128, '6e284c');
    bead(bfaceA, [s * 0.185, -0.072, 0.038], 0.104, '240b36');
    bfaceA.dot([s * 0.185, -0.172, 0.014], ax(s * 0.1, -1, -0.05), 0.052, '5d2a85');
    bead(bfaceA, [s * 0.185 - 0.034, -0.172, 0.074], 0.035, 'ffffff', 0.98);
    bead(bfaceA, [s * 0.185 + 0.038, -0.168, -0.006], 0.018, 'ffe6ff', 0.98);
    bfaceA.dot([s * 0.39, -0.078, -0.092], ax(s * 0.42, -0.9, -0.08), 0.112, 'ff6552');
    bfaceA.dot([s * 0.36, -0.105, -0.058], ax(s * 0.35, -0.93, 0.06), 0.032, 'ffd9b3');
  }
  sweep(bfaceA, [
    [-0.085, -0.082, -0.118, 0.018, 0.016],
    [0, -0.095, -0.145, 0.022, 0.018],
    [0.085, -0.082, -0.118, 0.018, 0.016]
  ], 'cf4532', 0.038, AX_Z);

  // Baby Body
  const babyE = scene.joint(`${id}_baby_e`, root.key, [0, 0, 0]);
  babyE.drive(id, babyDrive);
  bead(babyE, [0, 0, 1.15], 0.025, 'ff7a2e');

  const babyA = scene.joint(`${id}_baby_a`, babyE.key, [0, 0, 0]);
  babyA.animate(80, t => {
    const {hop, sx, sz, spin, sway} = babyPose(t);
    return trs([sway, 0, hop], [sx, sx, sz], spin);
  });
  loft(babyA, [
    [0.24, 0.06, 0.05, 0, 0],
    [0.32, 0.56, 0.48, -0.03, 0],
    [0.50, 0.94, 0.76, -0.05, 0],
    [0.74, 1.12, 0.85, -0.06, 0],
    [0.96, 1.15, 0.86, -0.05, 0],
    [1.18, 1.08, 0.83, -0.03, 0],
    [1.40, 1.03, 0.81, -0.01, 0],
    [1.62, 0.96, 0.77, 0.01, 0],
    [1.82, 0.81, 0.67, 0.03, 0],
    [1.98, 0.54, 0.46, 0.04, 0],
    [2.10, 0.24, 0.21, 0.04, 0],
    [2.18, 0.03, 0.03, 0.04, 0]
  ], babyFurColor, 0.068);

  for (const s of [-1, 1]) {
    sweep(babyA, [
      [s * 0.92, -0.10, 0.68, 0.14, 0.12],
      [s * 1.12, -0.04, 0.62, 0.16, 0.12],
      [s * 1.18, 0.04, 0.52, 0.04, 0.035]
    ], ([x, y, z], t) => tint(mixHex('f5682a', 'ffb266', t), 0.98), 0.054, AX_Y);
    sweep(babyA, [
      [s * 0.86, -0.22, 1.16, 0.12, 0.10],
      [s * 1.04, -0.12, 1.10, 0.13, 0.10],
      [s * 1.08, -0.04, 1.00, 0.035, 0.03]
    ], ([x, y, z], t) => tint(mixHex('ff853d', 'ffc88a', t), 0.98), 0.054, AX_Y);
  }
  for (const ang of [-0.36, 0, 0.36]) {
    sweep(babyA, [
      [Math.sin(ang) * 0.16, 0.72, 0.72, 0.12, 0.10],
      [Math.sin(ang) * 0.32, 0.96, 0.86, 0.13, 0.09],
      [Math.sin(ang) * 0.42, 1.12, 1.02, 0.03, 0.025]
    ], ([x, y, z], t) => tint(mixHex('f26226', 'ffd37a', t), 1.0), 0.054, AX_Z);
  }

  // Baby Cream Fluffy Bib
  const bib = scene.joint(`${id}_bib`, babyA.key, [0, -0.68, 1.06]);
  bib.animate(80, t => {
    const u = t % 1;
    return trs([0, 0, Math.sin(tau * 4 * u - 0.5) * 0.03], 1, Math.sin(tau * 4 * u - 0.4) * 5, AX_X);
  });
  sweep(bib, [
    [-0.78, 0.38, 0.12, 0.14, 0.14],
    [-0.46, 0.02, 0.02, 0.21, 0.19],
    [0, -0.14, -0.04, 0.24, 0.21],
    [0.46, 0.02, 0.02, 0.21, 0.19],
    [0.78, 0.38, 0.12, 0.14, 0.14]
  ], ([x, y, z], t) => tint(mixHex('f0d2a8', 'fff7e6', clamp(0.45 + z * 1.4 - y * 0.4)), 0.98), 0.050, AX_Z);
  for (let i = -2; i <= 2; i++) {
    const u = i / 2;
    const bx = u * 0.54, by = -0.14 + u * u * 0.24, dip = -0.26 + Math.abs(u) * 0.10;
    sweep(bib, [
      [bx, by + 0.04, 0.02, 0.14, 0.11],
      [bx * 1.06, by - 0.08, dip * 0.58, 0.165, 0.12],
      [bx * 1.10, by - 0.03, dip, 0.045, 0.04]
    ], ([x, y, z], t) => tint(mixHex('e8c494', 'fff8eb', clamp(0.35 + (1 - t) * 0.55)), 1.0), 0.050, AX_Y);
  }
  bead(bib, [0, -0.28, 0.04], 0.065, 'f7c33e', 0.35);
  bib.dot([0, -0.345, 0.04], ax(0, -1, 0), 0.028, 'd9381e');

  // Baby Crown Jade Clasp
  const bcrown = scene.joint(`${id}_bcrown`, babyA.key, [0, -0.14, 2.08]);
  addJadeDisc(bcrown, 0, -0.02, 0.04, 0.11, 0.040);

  // Baby Golden Twisted Curling Ribbon Antennae
  for (const [tag, s] of [['l', -1], ['r', 1]]) {
    const ant = scene.joint(`${id}_ant_${tag}`, babyA.key, [s * 0.14, -0.08, 2.08]);
    ant.animate(80, t => {
      const u = t % 1;
      return trs([0, 0, 0], 1, s * (6 + Math.sin(tau * 4 * u - 0.6 * s) * 10), AX_Y);
    });
    const rib = [], wire = [];
    for (let i = 0; i <= 10; i++) {
      const u = i / 10;
      const curl = u > 0.62 ? (u - 0.62) / 0.38 : 0;
      const px = s * (0.04 + u * 0.44 - Math.sin(curl * Math.PI * 1.35) * 0.14);
      const pz = u * 0.60 + Math.sin(u * Math.PI) * 0.10 - (1 - Math.cos(curl * Math.PI * 1.25)) * 0.12;
      const py = -0.04 * Math.sin(u * Math.PI) + Math.sin(u * tau * 1.5) * 0.045;
      const tw = Math.cos(u * tau * 2.2);
      const r1 = 0.022 + 0.046 * (0.5 + 0.5 * tw) * (1 - 0.45 * u);
      const r2 = 0.022 + 0.046 * (0.5 - 0.5 * tw) * (1 - 0.45 * u);
      rib.push([px, py, pz, r1, r2]);
      wire.push([px + s * Math.sin(u * tau * 2.2) * 0.032, py - Math.cos(u * tau * 2.2) * 0.032, pz, 0.022 * (1 - 0.4 * u), 0.022 * (1 - 0.4 * u)]);
    }
    sweep(ant, rib, ([x, y, z], t) => tint(mixHex('de8e1b', 'fff09e', 0.45 + 0.5 * Math.sin(t * 14)), 1.02), 0.042, AX_Y);
    sweep(ant, wire, goldColor, 0.044, AX_Y);
    const tip = rib[10];
    bead(ant, [tip[0], tip[1], tip[2]], 0.042, 'ffe885', 0.55);
  }

  // Baby Tiny Golden Yellow Wings
  for (const [tag, s] of [['l', -1], ['r', 1]]) {
    const bw = scene.joint(`${id}_bwing_${tag}`, babyA.key, [s * 0.96, 0.04, 1.38]);
    bw.animate(80, t => {
      const u = t % 1;
      const flap = Math.sin(tau * 12 * u) * (14 + 12 * Math.max(0, Math.sin(tau * 4 * u)));
      return trs([0, 0, 0], 1, s * (-10 + flap), AX_Y);
    });
    for (let i = 0; i < 3; i++) {
      const u = i / 2;
      const ang = -0.35 + u * 0.85, len = 0.42 + u * 0.14;
      sweep(bw, [
        [0, 0.02 * i, -0.08 + u * 0.16, 0.065, 0.026],
        [s * Math.cos(ang) * len * 0.55, 0.06, -0.06 + u * 0.16 + Math.sin(ang) * len * 0.55, 0.105, 0.028],
        [s * Math.cos(ang) * len, 0.10, -0.04 + u * 0.16 + Math.sin(ang) * len, 0.024, 0.016]
      ], ([x, y, z], t) => tint(mixHex('f5a21d', 'fff4b5', clamp(0.25 + t * 0.75)), 1.02), 0.046, AX_Y);
    }
    for (let i = 0; i < 2; i++) {
      sweep(bw, [
        [0, -0.03, -0.05 + i * 0.11, 0.055, 0.028],
        [s * 0.22, -0.01, -0.06 + i * 0.13, 0.08, 0.028],
        [s * 0.34, 0.02, -0.04 + i * 0.15, 0.025, 0.016]
      ], ([x, y, z], t) => tint(mixHex('f26522', 'ffd452', t), 1.0), 0.046, AX_Y);
    }
  }

  // Baby Tiny Feet
  for (const [tag, s, ph] of [['l', -1, 0], ['r', 1, Math.PI]]) {
    const bf = scene.joint(`${id}_bfoot_${tag}`, babyA.key, [s * 0.36, -0.10, 0.24]);
    bf.animate(80, t => {
      const u = t % 1;
      const kick = Math.max(0, Math.sin(tau * 4 * u)) * Math.sin(tau * 4 * u + ph) * 24;
      return trs([0, 0, 0], 1, kick, AX_X);
    });
    sweep(bf, [
      [0, 0.02, 0.04, 0.12, 0.11],
      [0, -0.05, -0.12, 0.13, 0.13],
      [0, -0.14, -0.18, 0.10, 0.075]
    ], ([x, y, z], t) => tint(mixHex('ff9d42', 'ffd98a', t), 1.0), 0.044, AX_X);
    for (const dx of [-0.085, 0, 0.085]) {
      sweep(bf, [
        [dx * 0.7, -0.12, -0.16, 0.045, 0.042],
        [dx, -0.22, -0.19, 0.048, 0.042],
        [dx * 1.05, -0.27, -0.20, 0.022, 0.020]
      ], 'ffe099', 0.042, AX_X);
    }
  }

  // Adult Evolution Drives
  const adultDrive = phases.map(({t,y,z,body})=>[
    t, trs([0, y + .42*body, z - 3.08*body], body),
  ]);
  const hoverZ = t => Math.sin(tau * (t % 1)) * 0.075;

  // Adult Mythic Masked Head under dijiang_head
  const amaskE = scene.joint(`${id}_amask_e`, head.key, [0, 0, 0]);
  amaskE.drive(id, phases.map(({t,mask})=>{
    const drop = clamp(1-mask/.577);
    return [t, trs([0,-.071*drop,.49*drop],mask)];
  }));
  bead(amaskE, [0, 0.14, 0], 0.024, 'c98f28');

  const amaskA = scene.joint(`${id}_amask_a`, amaskE.key, [0, 0, 0]);
  amaskA.animate(80, t => {
    const u = t % 1;
    return trs([0, 0, hoverZ(u)], 1, Math.sin(tau * 2 * u) * 3.5, AX_X);
  });
  loft(amaskA, [
    [-0.42, 0.04, 0.04, 0, 0],
    [-0.32, 0.22, 0.20, -0.02, 0],
    [-0.14, 0.38, 0.29, -0.03, 0],
    [0.06, 0.46, 0.32, -0.02, 0],
    [0.24, 0.44, 0.30, 0, 0],
    [0.38, 0.30, 0.24, 0.02, 0],
    [0.46, 0.05, 0.05, 0.03, 0]
  ], ([x, y, z], t) => {
    const cheekMark = y < -0.14 && Math.abs(x) > 0.14 && z > -0.24 && z < 0.02;
    const base = cheekMark ? mixHex('a82012', 'd9381e', t) : mixHex('c48a20', 'ffe07d', clamp(0.25 + (y < 0 ? 0.5 : 0.1) + z * 0.4));
    return tint(base, 0.94 + 0.10 * Math.cos(x * 8 + z * 6));
  }, 0.046);

  // Mask Sculpted Horns, Nose Bridge, Eyes, Ears, Crown, Jade #1
  amaskA.box([0, -0.32, -0.02], [0.085, 0.09, 0.34], 'f5c852', 0.042);
  bead(amaskA, [0, -0.34, 0.20], 0.062, '30e8da', 0.9);
  amaskA.dot([0, -0.33, 0.20], ax(0, -1, 0), 0.095, 'b82314');
  for (const s of [-1, 1]) {
    sweep(amaskA, [
      [s * 0.04, -0.32, 0.12, 0.052, 0.045],
      [s * 0.24, -0.30, 0.22, 0.062, 0.048],
      [s * 0.46, -0.20, 0.32, 0.055, 0.042],
      [s * 0.58, -0.12, 0.48, 0.022, 0.018]
    ], goldColor, 0.042, AX_Y);
    amaskA.dot([s * 0.26, -0.34, 0.21], ax(s * 0.3, -0.95, 0.1), 0.032, '32e0d2');
    amaskA.box([s * 0.20, -0.295, 0.055], [0.18, 0.055, 0.095], '29140c', 0.040, 0, s * 14);
    bead(amaskA, [s * 0.20, -0.315, 0.055], 0.058, '4cf5e7', 0.98);
    amaskA.dot([s * 0.20, -0.375, 0.062], ax(s * 0.2, -0.98, 0.05), 0.024, 'fff7cc');
    sweep(amaskA, [
      [s * 0.42, -0.08, 0.16, 0.05, 0.035],
      [s * 0.58, -0.10, 0.02, 0.075, 0.035],
      [s * 0.54, -0.08, -0.16, 0.055, 0.03],
      [s * 0.42, -0.06, -0.22, 0.025, 0.02]
    ], bronzeColor, 0.044, AX_Y);
    bead(amaskA, [s * 0.56, -0.12, -0.18], 0.048, '2ec9bc', 0.45);
  }
  amaskA.box([0, -0.10, 0.44], [0.46, 0.24, 0.11], 'd99f2c', 0.048);
  amaskA.box([0, -0.14, 0.53], [0.28, 0.18, 0.10], 'f5c852', 0.046);
  // Jade Ornament #1: Crown Celadon Huang Crescent
  sweep(amaskA, [
    [-0.36, -0.14, 0.48, 0.055, 0.038],
    [-0.20, -0.18, 0.60, 0.085, 0.046],
    [0, -0.20, 0.65, 0.095, 0.048],
    [0.20, -0.18, 0.60, 0.085, 0.046],
    [0.36, -0.14, 0.48, 0.055, 0.038]
  ], jadeColor, 0.042, AX_Y);
  bead(amaskA, [0, -0.24, 0.65], 0.048, 'ffe27a', 0.7);

  // Adult Torso, Shoulder Mantle, Lotus Skirt & Jade #2
  const adultE = scene.joint(`${id}_adult_e`, root.key, [0, 0, 0]);
  adultE.drive(id, adultDrive);
  bead(adultE, [0, 0, 1.85], 0.025, 'b82918');

  const adultA = scene.joint(`${id}_adult_a`, adultE.key, [0, 0, 0]);
  adultA.animate(80, t => trs([0, 0, hoverZ(t)]));
  loft(adultA, [
    [0.82, 0.08, 0.06, 0.04, 0],
    [0.98, 0.56, 0.44, 0.02, 0],
    [1.24, 0.72, 0.52, -0.02, 0],
    [1.54, 0.48, 0.40, -0.04, 0],
    [1.82, 0.56, 0.44, -0.05, 0],
    [2.16, 0.80, 0.58, -0.06, 0],
    [2.48, 0.86, 0.56, -0.04, 0],
    [2.72, 0.54, 0.42, -0.08, 0],
    [2.88, 0.24, 0.22, -0.18, 0]
  ], ([x, y, z], t) => {
    const band = Math.sin(z * 16) > 0.55 || (z > 1.50 && z < 1.72);
    const base = band ? mixHex('c48a1e', 'ffe07d', clamp(0.3 + (y < 0 ? 0.5 : 0))) : mixHex('911a0e', 'e03c20', clamp(0.25 + t * 0.65));
    return tint(base, 0.90 + 0.14 * Math.cos(x * 6 + z * 8));
  }, 0.082);

  // Cloud-Shoulder Collar Mantle
  const collar = [];
  for (let i = 0; i <= 18; i++) {
    const a = (i / 18) * tau;
    const lobe = 1 + 0.16 * Math.cos(a * 4);
    collar.push([Math.cos(a) * 0.86 * lobe, Math.sin(a) * 0.58 * lobe - 0.05, 2.58 - Math.cos(a * 2) * 0.08, 0.20, 0.09]);
  }
  sweep(adultA, collar, ([x, y, z], t) => tint(Math.abs(Math.sin(t * 24)) > 0.72 ? 'f5c852' : 'b82716', 0.98), 0.070, AX_Z);
  for (const s of [-1, 1]) {
    adultA.dot([s * 0.62, -0.46, 2.54], ax(s * 0.5, -0.85, 0.12), 0.062, '30dfd2');
    adultA.box([s * 0.42, -0.52, 1.62], [0.22, 0.08, 0.16], 'e8b438', 0.056, 0, s * 16);
    adultA.dot([s * 0.42, -0.57, 1.62], ax(s * 0.35, -0.94, 0), 0.044, '34e2d4');
  }
  // Flaring Lotus Ceremonial Skirt Petals
  for (let i = 0; i < 6; i++) {
    const a = -Math.PI * 0.88 + (i / 5) * Math.PI * 0.76;
    const dx = Math.cos(a), dy = Math.sin(a);
    sweep(adultA, [
      [dx * 0.48, dy * 0.40 - 0.02, 1.50, 0.16, 0.045],
      [dx * 0.76, dy * 0.58 - 0.04, 1.18, 0.22, 0.048],
      [dx * 0.90, dy * 0.66 - 0.05, 0.86, 0.05, 0.028]
    ], ([x, y, z], t) => tint(t > 0.76 ? 'f5c852' : mixHex('9e1d10', 'd9381e', t), 0.96), 0.078, AX_Z);
  }
  // Jade Ornament #2: Chest Bi-Disc Medallion
  addJadeDisc(adultA, 0, -0.62, 2.16, 0.28, 0.044);

  // Adult Elongated S-Curved Celestial Tail
  const tail = scene.joint(`${id}_tail`, adultA.key, [0, 0.38, 1.18]);
  tail.animate(80, t => trs([0, 0, 0], 1, Math.sin(tau * (t % 1) - 0.6) * 8, AX_Z));
  sweep(tail, [
    [0, 0, 0, 0.22, 0.19],
    [0.24, 0.46, -0.34, 0.18, 0.15],
    [0.64, 0.82, -0.58, 0.14, 0.12],
    [1.06, 0.86, -0.36, 0.11, 0.09],
    [1.36, 0.66, 0.02, 0.06, 0.05]
  ], ([x, y, z], t) => tint(Math.sin(t * 22) > 0.45 ? 'f0bc42' : mixHex('a31e10', 'de3c1e', t), 0.96), 0.082, AX_Z);
  for (let i = 0; i < 5; i++) {
    const u = (i - 2) / 2;
    sweep(tail, [
      [1.22, 0.72, -0.10, 0.06, 0.025],
      [1.58 + u * 0.18, 0.60 + Math.abs(u) * 0.15, 0.12 + u * 0.28, 0.13, 0.028],
      [1.92 + u * 0.24, 0.46 + Math.abs(u) * 0.22, 0.32 + u * 0.44, 0.024, 0.015]
    ], featherColor, 0.075, AX_Y);
  }

  // Jade Ornaments #5 & #6: Hanging Celadon Hip Pendants
  for (const [tag, s] of [['l', -1], ['r', 1]]) {
    const jp = scene.joint(`${id}_jade_${tag}`, adultA.key, [s * 1.12, -0.30, 1.54]);
    jp.animate(80, t => trs([0, 0, 0], 1, s * (4 + Math.sin(tau * (t % 1) - 0.5) * 6), AX_Y));
    sweep(jp, [[s * -0.32, 0.10, 0.18, 0.03, 0.03], [s * -0.10, 0.02, 0.10, 0.03, 0.03], [0, 0, -0.02, 0.032, 0.032]], goldColor, 0.044, AX_Y);
    addJadeDisc(jp, 0, 0, -0.24, 0.22, 0.044);
    sweep(jp, [[0, 0, -0.46, 0.045, 0.038], [s * 0.03, 0.02, -0.68, 0.075, 0.045], [s * 0.05, 0.04, -0.84, 0.022, 0.018]], ([x, y, z], t) => tint(mixHex('c92c16', 'f7c64a', t), 1.0), 0.048, AX_Y);
  }

  // Adult Gilt-Bronze Sun-Disc Halo with 12 Radial Sculpted Feathers
  const haloE = scene.joint(`${id}_halo_e`, adultA.key, [0, 0.36, 3.36]);
  haloE.drive(id, [
    [0, trs([0, 0, 0], 0.18)],
    [0.40, trs([0, 0, 0], 0.22)],
    [0.52, trs([0, 0, 0], 0.62)],
    [0.85, trs([0, 0, 0], 1.06)],
    [1, trs([0, 0, 0], 1)]
  ]);
  bead(haloE, [0, 0, 0], 0.024, 'd99e2b');

  const haloA = scene.joint(`${id}_halo_a`, haloE.key, [0, 0, 0]);
  haloA.animate(80, t => {
    const u = t % 1;
    const sc = 1 + Math.sin(tau * 2 * u) * 0.018;
    return trs([0, 0, 0], sc, Math.sin(tau * u) * 7, AX_Y);
  });
  sweep(haloA, ringXZ(0, 0, 0, 0.96, 24, 0.082, 0.044), bronzeColor, 0.068, AX_Y);
  sweep(haloA, ringXZ(0, 0, 0, 1.42, 28, 0.105, 0.048), bronzeColor, 0.074, AX_Y);
  for (let i = 0; i < 8; i++) {
    const a = (i / 8) * tau, ca = Math.cos(a), sa = Math.sin(a);
    sweep(haloA, [
      [ca * 0.96, 0, sa * 0.96, 0.042, 0.036],
      [ca * 1.19, -0.02, sa * 1.19, 0.056, 0.038],
      [ca * 1.42, 0, sa * 1.42, 0.042, 0.036]
    ], goldColor, 0.054, AX_Y);
    bead(haloA, [ca * 1.42, -0.06, sa * 1.42], 0.062, '30ded0', 0.55);
  }
  for (let i = 0; i < 12; i++) {
    const a = Math.PI * 0.5 + (i / 12) * tau, ca = Math.cos(a), sa = Math.sin(a);
    const tipR = i === 0 ? 2.04 : 1.92;
    const w = i === 0 ? 0.165 : 0.135;
    sweep(haloA, [
      [ca * 1.18, 0.02, sa * 1.18, w * 0.55, 0.030],
      [ca * 1.54, -0.02, sa * 1.54, w, 0.032],
      [ca * (tipR - 0.16), 0.01, sa * (tipR - 0.16), w * 0.65, 0.024],
      [ca * tipR, 0.03, sa * tipR, 0.018, 0.014]
    ], featherColor, 0.062, AX_Y);
    const ra = a + tau / 24;
    sweep(haloA, [
      [Math.cos(ra) * 1.42, 0, Math.sin(ra) * 1.42, 0.048, 0.030],
      [Math.cos(ra) * 1.60, -0.01, Math.sin(ra) * 1.60, 0.032, 0.022],
      [Math.cos(ra) * 1.72, 0, Math.sin(ra) * 1.72, 0.014, 0.012]
    ], goldColor, 0.056, AX_Y);
  }

  // Adult Fiery Scarlet & Gold Aura (root child for gather -> transform -> climax -> adult)
  const auraE = scene.joint(`${id}_aura_e`, root.key, [0,.26,0]);
  auraE.drive(id, phases.map(({t,z,body,fire})=>[
    t, trs([0,0,z-.73*body], [fire,fire,fire*(.72+.28*body)]),
  ]));
  bead(auraE, [0, 0.06, 0], 0.025, 'ff5514', 0.8);

  const auraA = scene.joint(`${id}_aura_a`, auraE.key, [0, 0, 0]);
  auraA.animate(80, t => {
    const u = t % 1;
    const pulse = 1 + Math.sin(tau * 2 * u) * 0.04;
    return trs([0, 0, Math.sin(tau * u - 0.5) * 0.09], [pulse, 1, pulse], Math.sin(tau * u) * 3, AX_Y);
  });
  for (const s of [-1, 1]) {
    sweep(auraA, [
      [s * 0.72, 0.18, -1.42, 0.05, 0.025],
      [s * 1.88, 0.26, -0.78, 0.12, 0.04],
      [s * 2.26, 0.22, 0.16, .155, .042],
      [s * 1.72, 0.28, 1.18, .105, .037],
      [s * 1.84, 0.24, 1.96, .083, .031],
      [s * 1.12, 0.18, 2.38, 0.03, 0.018]
    ], auraColor, 0.095, AX_Y);
    sweep(auraA, [
      [s * 0.92, 0.14, -0.42, 0.04, 0.02],
      [s * 1.48, 0.20, 0.36, 0.13, 0.032],
      [s * 1.24, 0.16, 1.24, 0.11, 0.028],
      [s * 1.46, 0.18, 1.88, 0.03, 0.016]
    ], auraColor, 0.092, AX_Y);
    const sparks = [
      [1.62, 0.06, -1.12, 0.052], [2.36, 0.10, -0.18, 0.064], [2.12, 0.12, 0.94, 0.055],
      [2.04, 0.10, 1.76, 0.060], [1.34, 0.08, 2.48, 0.058], [0.68, 0.08, 2.62, 0.046],
      [1.46, 0.04, -0.56, 0.045], [1.74, 0.06, 0.42, 0.048]
    ];
    for (let i = 0; i < sparks.length; i++) {
      const [px, py, pz, r] = sparks[i];
      bead(auraA, [s * px, py, pz], r, i % 2 ? 'ffd959' : 'ff4214', 0.98);
    }
  }

  // Four Golden Layered Reliquary Wings
  const wingsE = scene.joint(`${id}_wings_e`, adultA.key, [0, 0, 0]);
  wingsE.drive(id, [
    [0, trs([0, 0, 0], [0.35, 0.85, 0.85])],
    [.42, trs([0,0,0], [.578,.89,.91])],
    [.52, trs([0,0,0], [.767,.946,.96])],
    [0.85, trs([0, 0, 0], [1.05, 1.02, 1.04])],
    [1, trs([0, 0, 0], 1)]
  ]);
  bead(wingsE, [0, 0.05, 2.25], 0.024, 'b82918');

  for (const [tag, s] of [['ul', -1], ['ur', 1]]) {
    const w = scene.joint(`${id}_wing_${tag}`, wingsE.key, [s * 0.58, 0.08, 2.55]);
    w.animate(80, t => trs([0, 0, 0], 1, s * Math.sin(tau * (t % 1)) * 6.5, AX_Z));
    buildReliquaryWing(w, s, true);
  }
  for (const [tag, s] of [['ll', -1], ['lr', 1]]) {
    const w = scene.joint(`${id}_wing_${tag}`, wingsE.key, [s * 0.50, 0.14, 1.82]);
    w.animate(80, t => trs([0, 0, 0], 1, s * Math.sin(tau * (t % 1) - 0.9) * 7.5, AX_Z));
    buildReliquaryWing(w, s, false);
  }

  // Six Golden Clawed Feet (3 distinct readable pairs)
  const footSpecs = [
    ['1', 0.32, -0.14, 0.96, 0.10, -0.18, -0.78, 0.0],
    ['2', 0.54, 0.02, 1.06, 0.38, -0.08, -0.82, 0.8],
    ['3', 0.68, 0.20, 1.24, 0.68, 0.04, -0.82, 1.6]
  ];
  for (const [idx, hx, hy, hz, tx, ty, tz, ph] of footSpecs) {
    for (const [tag, s] of [['l', -1], ['r', 1]]) {
      const f = scene.joint(`${id}_foot_${tag}${idx}`, adultA.key, [s * hx, hy, hz]);
      f.animate(80, t => trs([0, 0, 0], 1, Math.sin(tau * (t % 1) + ph) * (idx === '1' ? 2.5 : 4.5), AX_X));
      buildClawedFoot(f, s, {ax: s * tx, ay: ty, az: tz});
    }
  }
}
