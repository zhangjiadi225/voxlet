import {sweep, loft, trs, bead, tau, tint} from '../../surface.mjs';

export function danfeng(scene, pet, index) {
  const X = [1, 0, 0], Y = [0, 1, 0], Z = [0, 0, 1];
  const S0 = 0.008;
  const yaw = pet.yaw ?? 18;
  const cl = (v, a = 0, b = 1) => (v < a ? a : v > b ? b : v);
  const mix = (a, b, f) => {
    const u = cl(f);
    return a.map((c,i)=>Math.round(c+(b[i]-c)*u));
  };
  const C = {
    deep: tint('6d1014', 1),
    card: tint('c8211c', 1),
    cinn: tint('df3220', 1),
    verm: tint('f45622', 1),
    tang: tint('ff8426', 1),
    goldDk: tint('c4861e', 1),
    gold: tint('f5be36', 1),
    lemon: tint('ffea68', 1),
    cream: tint('fff3b4', 1),
    peach: tint('ffcf8a', 1),
    jadeDk: tint('1d6e60', 1),
    jade: tint('60baa4', 1),
    jadeHi: tint('b8f0e0', 1),
    beakDk: tint('7d4914', 1),
    beak: tint('efc05e', 1),
    beakHi: tint('fff0bd', 1),
    plum: tint('34101c', 1)
  };

  const J = (name, parent, off = [0, 0, 0], buried = [0, 0, 0]) => {
    const j = scene.joint(name ? `${pet.id}_${name}` : pet.id, parent, off);
    bead(j, buried, 0.018, '781416');
    return j;
  };
  const D = (j, ks) => j.drive(pet.id, ks);
  const A = (j, fn) => j.animate(80, fn);
  const wf = (j, p0, p1, p2, w0, w1, w2, d, col, sp, ref = Y) => {
    const m0 = [p0[0] * .55 + p1[0] * .45, p0[1] * .55 + p1[1] * .45, p0[2] * .55 + p1[2] * .45];
    const m1 = [p1[0] * .45 + p2[0] * .55, p1[1] * .45 + p2[1] * .55, p1[2] * .45 + p2[2] * .55];
    sweep(j, [
      [p0[0], p0[1], p0[2], w0, d],
      [m0[0], m0[1], m0[2], (w0 + w1) * .54, d * 1.06],
      [p1[0], p1[1], p1[2], w1, d],
      [m1[0], m1[1], m1[2], w1 * .72 + w2 * .28, d * .78],
      [p2[0], p2[1], p2[2], w2, d * .45]
    ], col, sp, ref);
  };

  // Hand-painted Shan Hai Jing surface color shaders
  const colBabyBody = ([x, y, z], t) => {
    const front = cl((-y - 0.12) * 1.35);
    const sc = 0.5 + 0.5 * Math.sin(t * 34 + Math.cos(x * 7.5) * 1.6);
    const base = mix(C.deep, C.card, cl(0.28 + t * 0.72));
    const chest = mix(C.cinn, mix(C.tang, C.peach, cl(0.35 + sc * 0.55)), front * cl(1.1 - Math.abs(t - 0.52) * 1.6));
    return mix(base, chest, front * 0.85);
  };
  const colBabyHead = ([x, y, z], t) => {
    const front = cl((-y - 0.16) * 1.6);
    const mask = front * cl(1 - Math.hypot(x * 1.35, (z + 0.04) * 1.7));
    const top = mix(C.card, C.cinn, cl(t * 1.1));
    return mix(top, mix(C.peach, C.cream, cl(0.4 + mask * 0.6)), mask * 0.88);
  };
  const colBabyTail = (p, t, c) => {
    const barb = 0.5 + 0.5 * Math.sin((t * 12 - Math.abs(c) * 1.4) * tau);
    if (t < 0.38) return mix(C.deep, C.card, t / 0.38);
    if (t < 0.68) return mix(C.cinn, C.tang, (t - 0.38) / 0.30);
    return mix(C.gold, C.lemon, cl((t - 0.68) / 0.28 + barb * 0.22));
  };
  const colGoldFire = (p, t, c) => {
    const edge = cl(Math.abs(c));
    const core = t < 0.45 ? mix(C.goldDk, C.gold, t / 0.45) : mix(C.gold, C.lemon, (t - 0.45) / 0.55);
    return mix(core, C.verm, cl((t - 0.78) * 3.5) * edge * 0.65);
  };
  const colBeak = ([x, y, z], t) => (t < 0.65 ? mix(C.beak, C.beakHi, cl(0.35 + (z + 0.12) * 2.2)) : mix(C.beak, C.beakDk, (t - 0.65) / 0.35));
  const colAdultBody = ([x, y, z], t) => {
    const front = cl((-y - 0.05) * 1.4);
    const tier = 0.5 + 0.5 * Math.sin(t * 28 + Math.cos(x * 8) * 1.4);
    const back = mix(C.deep, C.card, cl(0.25 + t * 0.75));
    const breast = mix(C.cinn, mix(C.verm, C.gold, tier * 0.55), front);
    return mix(back, breast, front * 0.82);
  };
  const colNeck = ([x, y, z], t) => {
    const front = cl((-y + 0.1) * 1.5);
    const sc = 0.5 + 0.5 * Math.sin(t * 32 + Math.abs(x) * 9);
    return mix(mix(C.card, C.verm, t * 0.7), mix(C.tang, C.gold, sc * 0.7), front * 0.72);
  };
  const colCovert = (p, t, c) => {
    const edge = cl((Math.abs(c) - 0.62) * 3.0);
    if (t > 0.82) return mix(C.jade, C.gold, cl((t - 0.82) * 5.2));
    return mix(mix(C.deep, C.cinn, cl(0.2 + t * 0.9)), C.gold, edge * 0.42);
  };
  const colSecondary = (p, t, c) => {
    const barb = 0.5 + 0.5 * Math.sin((t * 14 - Math.abs(c) * 1.8) * tau);
    const shaft = cl(1 - Math.abs(c) * 4.5);
    const notch = t - .063 * c*c;
    if (notch>.654 && notch<.73) return mix(C.deep, C.card, barb);
    let col = t < 0.45 ? mix(C.card, C.verm, t / 0.45) : t < 0.78 ? mix(C.verm, C.tang, (t - 0.45) / 0.33) : mix(C.gold, C.lemon, (t - 0.78) / 0.22);
    col = mix(col, C.gold, barb * 0.16);
    return mix(col, C.cream, shaft * 0.48);
  };
  const colPrimary = (p, t, c) => {
    const barb = 0.5 + 0.5 * Math.sin((t * 16 - Math.abs(c) * 1.8) * tau);
    const shaft = cl(1 - Math.abs(c) * 4.8);
    let col = t < .27 ? mix(C.deep, C.verm, t/.27) : t < .68 ? mix(C.verm, C.gold, (t-.27)/.41) : mix(C.gold, C.cream, (t-.68)/.32);
    col = mix(col, C.cream, shaft * 0.58 + barb * 0.14);
    return col;
  };
  const colBannerMid = (p, t, c) => {
    const edge = cl((Math.abs(c) - 0.68) * 3.4);
    const band = 0.5 + 0.5 * Math.sin((t * 9 - Math.abs(c) * 1.2) * tau);
    const core = mix(C.card, C.verm, cl(t * 0.9 + band * 0.25));
    const banded = mix(core, C.jadeDk, cl((band - 0.72) * 3.2) * (1 - edge) * 0.65);
    return mix(banded, mix(C.gold, C.lemon, t * 0.6), edge * 0.85);
  };
  const colBannerFinial = (p, t, c) => {
    const r = Math.hypot((t - 0.64) * 4.4, c * 1.28);
    if (r < 0.30) return mix(C.jadeHi, C.jade, r / 0.30);
    if (r < 0.52) return mix(C.jade, C.jadeDk, (r - 0.30) / 0.22);
    if (r < 0.74) return mix(C.gold, C.lemon, (r - 0.52) / 0.22);
    if (r < 0.92) return mix(C.verm, C.cinn, (r - 0.74) / 0.18);
    const edge = cl((Math.abs(c) - 0.66) * 3.0);
    const base = t < 0.76 ? mix(C.cinn, C.tang, t / 0.76) : mix(C.gold, C.lemon, (t - 0.76) / 0.24);
    return mix(base, C.lemon, edge * 0.72);
  };
  const colRacket = (p, t, c) => {
    const r = Math.hypot((t - 0.56) * 3.8, c * 1.25);
    if (r < 0.36) return mix(C.jadeHi, C.jade, r / 0.36);
    if (r < 0.60) return C.jadeDk;
    if (r < 0.82) return C.gold;
    return mix(C.verm, C.lemon, cl((t - 0.4) * 1.4));
  };

  // Draw forward of the maple and bank towards the saddle as the wings open.
  const root = J('', 'shore', pet.at, [0, 0, 2.24]);
  D(root, [
    [0, trs([0, 0, 0], 1, yaw)],
    [.2, trs([0, 0, 0], 1, yaw - 7)],
    [.34, trs([.05, -.13, .16], 1, yaw - 16)],
    [.46, trs([.446, -.42, .912], 1, yaw - 12)],
    [.62, trs([1.369, -.873, 2.76], .987, yaw + 1)],
    [.81, trs([2.664, -1.167, 4.484], .937, yaw + 12)],
    [.9, trs([3.131, -1.208, 4.906], .926, yaw + 10)],
    [1, trs([3.3, -1.2, 4.78], .947, yaw + 5)],
  ]);

  const lift = J('lift', root.key, [0, 0, 0], [0, 0.15, 2.30]);
  A(lift, t => {
    const p = 0.5 - 0.5 * Math.cos(tau * 3 * t);
    return trs([.05 * Math.sin(tau * t), -.067 * p, .358 * Math.pow(p, 1.45)], 1, 3.1 * Math.sin(tau * t), Z);
  });

  // Use a single moving neckline for both skulls, both bodies and the pick
  // target. The larger skull opens over the chick just as the neck uncoils.
  // Progress, face Y/Z, chick body/head scales, phoenix body/head scales.
  const molt = [
    [0, -.16, 2.18, 1, 1, S0, S0],
    [.2, -.24, 1.94, .89, 1.04, S0, S0],
    [.28, -.21, 2.13, .947, .98, .23, .32],
    [.34, -.18, 2.49, .716, .814, .41, .734],
    [.374, -.146, 2.664, .398, .611, .514, .91],
    [.394, -.122, 2.744, .166, .299, .545, 1.042],
    [.42, -.087, 2.86, S0, S0, .59, 1.11],
    [.48, -.04, 3.035, S0, S0, .675, .98],
    [.57, -.021, 3.47, S0, S0, .779, .942],
    [.72, -.02, 4.22, S0, S0, .96, 1.08],
    [.85, -.02, 4.537, S0, S0, 1.03, 1.174],
    [1, -.02, 4.4, S0, S0, 1, 1.15],
  ];
  const head = J('head', lift.key);
  D(head, molt.map(([t,y,z]) => [t, trs([0,y,z])]));

  // === BABY HEAD ===
  const bheadD = J('bhead_d', head.key);
  D(bheadD, molt.map(([t,,,,scale]) => [t, trs([0,0,0], scale)]));
  const bhead = J('bhead', bheadD.key);
  A(bhead, t => trs([0, 0, 0], 1, 7 * Math.sin(tau * t), Y));

  loft(bhead, [
    [-0.50, 0.36, 0.36, 0.06], [-0.34, 0.62, 0.58, 0.03], [-0.14, 0.68, 0.64, 0.01],
    [0.06, 0.64, 0.61, 0.00], [0.24, 0.52, 0.50, 0.03], [0.38, 0.34, 0.34, 0.06], [0.45, 0.14, 0.15, 0.08]
  ], colBabyHead, 0.050);
  // Baby facial mask, cheeks, brows, expressive eyes, hooked chick beak, gold crest
  sweep(bhead, [[0, -0.54, 0.03, 0.11, 0.17], [0, -0.74, -0.01, 0.08, 0.12], [0, -0.87, -0.11, 0.026, 0.032]], colBeak, 0.038, X);
  sweep(bhead, [[0, -0.52, -0.07, 0.065, 0.13], [0, -0.70, -0.11, 0.042, 0.08], [0, -0.78, -0.14, 0.018, 0.026]], colBeak, 0.038, X);
  bead(bhead, [0, -0.56, 0.24], 0.062, '72d4bc', 0.35);
  sweep(bhead, [[0, -0.18, 0.36, 0.095, 0.048], [0, -0.04, 0.56, 0.085, 0.042], [0, 0.16, 0.64, 0.062, 0.032], [0, 0.34, 0.54, 0.022, 0.018]], colGoldFire, 0.040, X);
  for (const s of [-1, 1]) {
    // Cheek feather tufts & expressive sculpted brows
    wf(bhead, [0.46 * s, -0.34, -0.15], [0.64 * s, -0.22, -0.18], [0.76 * s, -0.04, -0.14], 0.11, 0.13, 0.03, 0.05, colBabyHead, 0.044);
    sweep(bhead, [[0.14 * s, -0.58, 0.17, 0.045, 0.052], [0.34 * s, -0.54, 0.21, 0.050, 0.055], [0.54 * s, -0.38, 0.18, 0.028, 0.034]], colGoldFire, 0.038, Z);
    // Expressive glossy eyes with warm iris, specular catchlights & golden corner lashes
    bead(bhead, [0.34 * s, -0.54, 0.04], 0.125, '140c16');
    bead(bhead, [0.35 * s, -0.60, -0.01], 0.072, 'f5b02a', 0.25);
    bead(bhead, [0.31 * s, -0.635, 0.085], 0.042, 'fffef8', 0.8);
    bead(bhead, [0.39 * s, -0.62, 0.01], 0.022, 'dcfcf2', 0.55);
    sweep(bhead, [[0.42 * s, -0.50, 0.09, 0.028, 0.028], [0.54 * s, -0.40, 0.14, 0.026, 0.024], [0.64 * s, -0.26, 0.19, 0.014, 0.014]], 'f5be36', 0.038, Z);
    // Side gold crest curls
    sweep(bhead, [[0.12 * s, -0.14, 0.36, 0.068, 0.038], [0.22 * s, 0.02, 0.52, 0.058, 0.032], [0.30 * s, 0.22, 0.46, 0.020, 0.016]], colGoldFire, 0.040, Y);
  }

  // === BABY BODY, WINGS, FOLDED TAIL & LEGS ===
  const babyD = J('baby_d', lift.key, [0, 0, 0], [0, 0, 1.12]);
  D(babyD, molt.map(([t,y,z,scale,,adult]) => {
    const chest = Math.max(1.06 * scale, 1.65 * adult);
    return [t, trs([0, y + .16 * scale, z - chest - 1.12 * scale], scale)];
  }));
  const bbody = J('bbody', babyD.key, [0, 0, 1.12]);
  A(bbody, t => {
    const ph = tau * 3 * t;
    const sn = Math.sin(ph);
    return trs([0, 0, 0], [1 - 0.03 * sn, 1 - 0.03 * sn, 1 + 0.05 * sn], 5 * sn, X);
  });
  loft(bbody, [
    [-0.74, 0.18, 0.18, 0.06], [-0.58, 0.64, 0.62, 0.04], [-0.30, 0.85, 0.80, 0.00],
    [0.04, 0.82, 0.78, -0.07], [0.38, 0.68, 0.64, -0.06], [0.64, 0.50, 0.48, -0.08], [0.84, 0.34, 0.34, -0.10]
  ], colBabyBody, 0.068);
  // Sculpted scalloped breast collar & celadon jade medallion
  sweep(bbody, [[-0.56, -0.44, 0.44, 0.08, 0.10], [-0.28, -0.66, 0.36, 0.09, 0.11], [0, -0.74, 0.32, 0.10, 0.12], [0.28, -0.66, 0.36, 0.09, 0.11], [0.56, -0.44, 0.44, 0.08, 0.10]], colCovert, 0.050, Z);
  sweep(bbody, [[-0.44, -0.56, 0.18, 0.065, 0.085], [0, -0.82, 0.12, 0.075, 0.095], [0.44, -0.56, 0.18, 0.065, 0.085]], colGoldFire, 0.052, Z);
  bead(bbody, [0, -0.78, 0.32], 0.082, '68c8b0', 0.32);

  // Baby wings (reach x = +-1.20 -> width 2.4)
  const bwingL = J('bwing_l', bbody.key, [-0.66, -0.02, 0.08]);
  const bwingR = J('bwing_r', bbody.key, [0.66, -0.02, 0.08]);
  A(bwingL, t => trs([0, 0, 0], 1, -24 * Math.sin(tau * 3 * t - 0.35) + 10, Y));
  A(bwingR, t => trs([0, 0, 0], 1, 24 * Math.sin(tau * 3 * t - 0.35) - 10, Y));
  for (const [bw, s] of [[bwingL, -1], [bwingR, 1]]) {
    sweep(bw, [[0, 0.02, 0.16, 0.22, 0.16], [0.22 * s, -0.04, 0.06, 0.24, 0.15], [0.38 * s, 0.04, -0.10, 0.16, 0.10]], colBabyBody, 0.055, Y);
    for (let i = 0; i < 5; i++) {
      const f = i / 4;
      wf(bw, [0.06 * s, 0.02 + f * 0.08, 0.12 - f * 0.24], [0.34 * s, 0.04 + f * 0.09, -0.04 - f * 0.26], [0.54 * s * (1 - f * 0.14), 0.14 + f * 0.08, -0.24 - f * 0.28], 0.09, 0.11, 0.032, 0.04, i < 2 ? colCovert : colSecondary, 0.052);
    }
  }

  // Baby rich red-and-lemon folded tail
  const btail = J('btail', bbody.key, [0, 0.56, -0.22]);
  A(btail, t => trs([0, 0, 0], 1, 14 * Math.sin(tau * 3 * t - 0.8), X));
  for (let i = 0; i < 7; i++) {
    const u = (i - 3) / 3;
    const len = 0.88 - Math.abs(u) * 0.18;
    const angX = u * 0.42 - 0.08;
    sweep(btail, [
      [u * 0.10, 0.00, -0.04, 0.05, 0.12],
      [angX * 0.55, len * 0.45, 0.18 - Math.abs(u) * 0.06, 0.048, 0.14],
      [angX, len * 0.84, 0.46 - Math.abs(u) * 0.12, 0.040, 0.15],
      [angX * 1.15, len, 0.64 - Math.abs(u) * 0.14, 0.022, 0.04]
    ], colBabyTail, 0.050, X);
  }

  // Baby legs & spread golden toes resting at z = 0
  const blegL = J('bleg_l', babyD.key, [-0.30, -0.04, 0.42]);
  const blegR = J('bleg_r', babyD.key, [0.30, -0.04, 0.42]);
  A(blegL, t => {
    const p = 0.5 - 0.5 * Math.cos(tau * 3 * t);
    return trs([0, 0, 0.10 * p], 1, 15 * p, X);
  });
  A(blegR, t => {
    const p = 0.5 - 0.5 * Math.cos(tau * 3 * t);
    return trs([0, 0, 0.10 * p], 1, 15 * p, X);
  });
  for (const [bl, s] of [[blegL, -1], [blegR, 1]]) {
    loft(bl, [[-0.14, 0.13, 0.13], [0.02, 0.19, 0.18], [0.16, 0.16, 0.16]], colBabyBody, 0.052);
    sweep(bl, [[0, 0.02, -0.08, 0.064, 0.062], [0, -0.02, -0.24, 0.054, 0.052], [0, -0.04, -0.37, 0.052, 0.050]], colBeak, 0.045, Y);
    for (const tx of [-0.11, 0, 0.11]) {
      sweep(bl, [[0, -0.04, -0.37, 0.040, 0.036], [tx * 0.6, -0.15, -0.385, 0.034, 0.030], [tx, -0.26, -0.39, 0.018, 0.020]], colBeak, 0.040, Z);
    }
    sweep(bl, [[0, -0.02, -0.37, 0.035, 0.032], [0.03 * s, 0.09, -0.38, 0.028, 0.026], [0.04 * s, 0.17, -0.39, 0.016, 0.018]], colBeak, 0.040, Z);
  }

  // === ADULT MAJESTIC FENGHUANG HEAD & ROYAL CREST ===
  const aheadD = J('ahead_d', head.key);
  D(aheadD, molt.map(([t,,,,,,scale]) => [t, trs([0,0,0], scale)]));
  const ahead = J('ahead', aheadD.key);
  A(ahead, t => {
    const p = 0.5 - 0.5 * Math.cos(tau * 3 * t);
    return trs([0, 0, -0.04 * p], 1, 4.5 * Math.sin(tau * 3 * t - 0.5), X);
  });

  // Aristocratic sculpted avian cranium & jaw
  sweep(ahead, [
    [0, 0.42, 0.15, 0.21, 0.21], [0, 0.14, 0.15, 0.35, 0.33], [0, -0.10, 0.08, 0.33, 0.29],
    [0, -0.32, 0.02, 0.21, 0.21], [0, -0.44, -0.02, 0.12, 0.12]
  ], colBabyHead, 0.045, Z);
  sweep(ahead, [[0, 0.20, -0.14, 0.18, 0.23], [0, -0.06, -0.15, 0.15, 0.21], [0, -0.32, -0.10, 0.09, 0.13]], colNeck, 0.046, X);
  // Detailed hooked golden phoenix beak (upper hooked maxilla + parted lower mandible + celadon cere)
  sweep(ahead, [
    [0, -0.36, 0.06, 0.12, 0.15], [0, -0.60, 0.04, 0.092, 0.105],
    [0, -0.82, -0.05, 0.060, 0.058], [0, -0.94, -0.22, 0.024, 0.018]
  ], colBeak, 0.038, X);
  sweep(ahead, [
    [0, -0.36, -0.08, 0.065, 0.12], [0, -0.58, -0.11, 0.046, 0.076], [0, -0.75, -0.15, 0.020, 0.024]
  ], colBeak, 0.038, X);
  bead(ahead, [0, -0.44, 0.12], 0.048, '6cc4ae', 0.35);
  // Imperial celadon-jade brow diadem gem & golden lotus bezel
  bead(ahead, [0, -0.34, 0.25], 0.074, '7ce0c6', 0.55);
  sweep(ahead, [[-0.14, -0.30, 0.21, 0.036, 0.036], [0, -0.36, 0.33, 0.044, 0.048], [0.14, -0.30, 0.21, 0.036, 0.036]], colGoldFire, 0.038, Y);
  for (const s of [-1, 1]) {
    // High-contrast fierce phoenix eyes
    bead(ahead, [0.27 * s, -0.234, 0.085], 0.099, '120a14');
    bead(ahead, [0.292 * s, -0.277, 0.072], 0.059, 'ffbe2e', 0.45);
    bead(ahead, [0.279 * s, -0.316, 0.111], 0.032, 'fffdf8', 0.85);
    // Sweeping gilded orbital brow & dramatic winged phoenix lashes
    sweep(ahead, [
      [0.13 * s, -0.33, 0.12, 0.034, 0.038], [0.29 * s, -0.22, 0.17, 0.042, 0.046],
      [0.46 * s, 0.08, 0.25, 0.044, 0.036], [0.58 * s, 0.36, 0.34, 0.018, 0.016]
    ], colGoldFire, 0.038, Z);
    sweep(ahead, [
      [0.17 * s, -0.30, 0.02, 0.024, 0.026], [0.32 * s, -0.18, 0.01, 0.030, 0.028], [0.48 * s, 0.10, 0.06, 0.016, 0.016]
    ], '60baa4', 0.038, Z);
    // Carved stepped cheek plumes framing the aristocratic face
    wf(ahead, [0.26 * s, -0.12, -0.05], [0.46 * s, 0.10, -0.04], [0.64 * s, 0.34, 0.04], 0.075, 0.10, 0.024, 0.032, colSecondary, 0.042);
    wf(ahead, [0.22 * s, -0.08, -0.14], [0.40 * s, 0.12, -0.16], [0.54 * s, 0.32, -0.12], 0.068, 0.085, 0.022, 0.030, colCovert, 0.044);
  }

  // Adult multi-plume royal crest with animated follow-through
  const acrest = J('acrest', ahead.key, [0, 0.16, 0.34]);
  A(acrest, t => trs([0, 0, 0], 1, 7.5 * Math.sin(tau * 3 * t - 1.05), X));
  sweep(acrest, [
    [0, -0.24, -0.06, 0.088, 0.044], [0, -0.04, 0.38, 0.095, 0.042],
    [0, 0.34, 0.66, 0.115, 0.036], [0, 0.76, 0.54, 0.026, 0.018]
  ], colGoldFire, 0.042, X);
  bead(acrest, [0, 0.34, 0.66], 0.048, '78dfc4', 0.45);
  for (const s of [-1, 1]) {
    sweep(acrest, [
      [0.08 * s, -0.20, -0.06, 0.068, 0.036], [0.20 * s, 0.06, 0.32, 0.082, 0.034],
      [0.36 * s, 0.44, 0.52, 0.092, 0.030], [0.48 * s, 0.78, 0.38, 0.022, 0.016]
    ], colSecondary, 0.044, Y);
    sweep(acrest, [
      [0.14 * s, -0.14, -0.10, 0.058, 0.032], [0.38 * s, 0.12, 0.18, 0.074, 0.030],
      [0.62 * s, 0.42, 0.28, 0.022, 0.016]
    ], colGoldFire, 0.044, Y);
  }

  // === ADULT IMPERIAL TORSO, SINUOUS NECK & SOARING TALONS ===
  const adultD = J('adult_d', lift.key, [0, 0, 0], [0, 0, 2.75]);
  D(adultD, molt.map(([t,y,z,,,scale]) => [t, trs([
    0, y + .02 * scale, z - 4.4 * scale - (scale < .02 ? .14 : 0),
  ], scale)]));
  const abody = J('abody', adultD.key, [0, 0.05, 2.75]);
  A(abody, t => trs([0, 0, 0], 1, 4.5 * Math.sin(tau * 3 * t - 0.25), X));

  sweep(abody, [
    [0, 0.68, -0.58, 0.24, 0.28], [0, 0.36, -0.34, 0.44, 0.48],
    [0, -0.02, -0.06, 0.56, 0.62], [0, -0.28, 0.18, 0.52, 0.64], [0, -0.34, 0.36, 0.36, 0.44]
  ], colAdultBody, 0.086, X);
  // 4 stepped carved chest plumage collars + luminous celadon jade pectoral plastron
  for (let i = 0; i < 4; i++) {
    const zc = 0.30 - i * 0.15;
    const yc = -0.60 - Math.sin(i * 0.7) * 0.09;
    const wx = 0.56 - i * 0.05;
    sweep(abody, [
      [-wx, yc + 0.28, zc + 0.07, 0.065, 0.095], [-wx * 0.5, yc + 0.06, zc + 0.02, 0.075, 0.105],
      [0, yc, zc, 0.082, 0.115], [wx * 0.5, yc + 0.06, zc + 0.02, 0.075, 0.105], [wx, yc + 0.28, zc + 0.07, 0.065, 0.095]
    ], i % 2 === 0 ? colCovert : colGoldFire, 0.056, Z);
  }
  sweep(abody, [
    [0, -0.66, 0.30, 0.05, 0.14], [0, -0.72, 0.14, 0.065, 0.21], [0, -0.66, -0.04, 0.05, 0.13], [0, -0.58, -0.18, 0.03, 0.04]
  ], '60baa4', 0.048, X);
  bead(abody, [0, -0.75, 0.16], 0.092, '88e6cc', 0.5);
  // Sculpted dorsal shoulder mantle cape
  for (const s of [-1, 1]) {
    wf(abody, [0.16 * s, 0.18, 0.38], [0.46 * s, 0.22, 0.22], [0.68 * s, 0.34, -0.08], 0.16, 0.20, 0.05, 0.055, colCovert, 0.074);
    wf(abody, [0.22 * s, 0.06, 0.42], [0.58 * s, 0.08, 0.36], [0.84 * s, 0.18, 0.16], 0.14, 0.18, 0.045, 0.05, colSecondary, 0.076);
  }

  // Long curved raised serpentine neck & stepped golden-cinnabar hackle mane
  const aneck = J('aneck', abody.key, [0, -0.32, 0.30]);
  A(aneck, t => trs([0, 0, 0], 1, -3.5 * Math.sin(tau * 3 * t - 0.4), X));
  sweep(aneck, [
    [0, -0.02, -0.10, 0.36, 0.38], [0, -0.14, 0.22, 0.30, 0.31], [0, 0.04, 0.62, 0.24, 0.24],
    [0, 0.24, 1.00, 0.21, 0.21], [0, 0.25, 1.32, 0.22, 0.20]
  ], colNeck, 0.062, X);
  // Stepped flame hackle plumes along nape & flared golden neck ruff
  for (let i = 0; i < 6; i++) {
    const f = i / 5;
    const ny = -0.02 + f * 0.36;
    const nz = 0.16 + f * 0.96;
    sweep(aneck, [
      [0, ny + 0.14, nz, 0.085, 0.046], [0, ny + 0.34, nz + 0.08, 0.095, 0.040], [0, ny + 0.56, nz + 0.02, 0.024, 0.018]
    ], colGoldFire, 0.048, X);
  }
  for (const s of [-1, 1]) {
    for (let i = 0; i < 3; i++) {
      const f = i / 2;
      wf(aneck, [0.22 * s, -0.08 + f * 0.14, 0.14 + f * 0.42], [0.44 * s, 0.08 + f * 0.18, 0.10 + f * 0.42], [0.62 * s, 0.28 + f * 0.20, -0.02 + f * 0.40], 0.07, 0.095, 0.024, 0.032, i === 1 ? colGoldFire : colSecondary, 0.052);
    }
  }

  // Adult soaring feathered thighs & poised imperial golden talons
  const alegL = J('aleg_l', abody.key, [-0.30, 0.14, -0.45]);
  const alegR = J('aleg_r', abody.key, [0.30, 0.14, -0.45]);
  A(alegL, t => trs([0, 0, 0], 1, 33 + 7 * Math.sin(tau * 3 * t - 0.9), X));
  A(alegR, t => trs([0, 0, 0], 1, 46 + 6 * Math.sin(tau * 3 * t - 1.05), X));
  for (const [al, s] of [[alegL, -1], [alegR, 1]]) {
    sweep(al, [[0, 0, 0.08, 0.22, 0.20], [0, 0.06, -0.14, 0.18, 0.16], [0, 0.08, -0.36, 0.10, 0.10]], colAdultBody, 0.058, X);
    sweep(al, [[0, 0.08, -0.32, 0.072, 0.068], [0, -0.02, -0.52, 0.056, 0.054], [0, -0.10, -0.70, 0.058, 0.056]], colBeak, 0.046, X);
    for (const tx of [-0.11, 0, 0.11]) {
      sweep(al, [[0, -0.10, -0.70, 0.038, 0.038], [tx * 0.65, -0.22, -0.76, 0.030, 0.030], [tx, -0.26, -0.88, 0.014, 0.016]], colBeak, 0.040, Z);
    }
    sweep(al, [[0, -0.08, -0.70, 0.034, 0.034], [0.02 * s, 0.04, -0.76, 0.026, 0.026], [0.03 * s, 0.08, -0.85, 0.013, 0.015]], colBeak, 0.040, Z);
  }

  // === ADULT EXPANSIVE SOARING WINGS (WINGSPAN ~10, HEIGHT < 7, 3-STAGE FOLLOW-THROUGH) ===
  const buildWing = (side, tag) => {
    const wd = J(`awing_${tag}d`, abody.key, [0.56 * side, -0.04, 0.42]);
    D(wd, [
      [0, trs([0, 0, 0], 1, -54 * side, Y)],
      [0.2, trs([0, 0, 0], 1, -54 * side, Y)],
      [0.52, trs([0, 0, 0], 1, -30 * side, Y)],
      [0.85, trs([0, 0, 0], 1.03, 5 * side, Y)],
      [1, trs()]
    ]);
    bead(wd, [0.22 * side, -0.16, 0.22], 0.082, '72d4bc', 0.42);

    // Stage 1: Inner wing (patagium, 2 covert tiers, 7 lush curved secondary feathers)
    const w1 = J(`awing_${tag}1`, wd.key);
    A(w1, t => trs([0, 0, 0], 1, 2.35 + side * (6.8 + 14.5 * Math.sin(tau * 3 * t)), Y));
    sweep(w1, [
      [0, 0, 0, 0.25, 0.16], [0.56 * side, -0.14, 0.42, 0.22, 0.14],
      [1.16 * side, -0.16, 0.78, 0.18, 0.11], [1.74 * side, -0.14, 1.05, 0.14, 0.09]
    ], colCovert, 0.086, Y);
    sweep(w1, [
      [0.10 * side, -0.14, 0.12, 0.09, 0.065], [0.90 * side, -0.22, 0.66, 0.075, 0.055], [1.72 * side, -0.20, 1.12, 0.06, 0.045]
    ], colGoldFire, 0.068, Y);
    for (let i = 0; i < 6; i++) {
      const f = i / 5;
      const bx = (0.18 + f * 1.44) * side;
      const bz = 0.12 + f * 0.90;
      wf(w1, [bx, -0.06, bz], [bx + 0.16 * side, 0.00, bz - 0.36], [bx + 0.34 * side, 0.08, bz - 0.74], 0.12, 0.16, 0.04, 0.04, colCovert, 0.084);
      wf(w1, [bx + 0.04 * side, 0.02, bz - 0.06], [bx + 0.24 * side, 0.08, bz - 0.56], [bx + 0.48 * side, 0.16, bz - 1.10], 0.13, 0.17, 0.045, 0.038, colSecondary, 0.088);
    }
    for (let i = 0; i < 7; i++) {
      const f = i / 6;
      const bx = (0.14 + f * 1.54) * side;
      const bz = 0.06 + f * 0.96;
      const len = 1.51 + Math.sin(f * Math.PI) * .56 + .074 * Math.sin(i * 4);
      wf(w1, [bx, 0.08 + f * 0.04, bz - 0.08], [bx + (0.28 + f * 0.18) * side, 0.14 + f * 0.05, bz - len * 0.54], [bx + (0.56 + f * 0.24) * side, 0.24 + f * 0.06, bz - len], 0.14, 0.193, 0.016, 0.034, colSecondary, 0.087);
    }

    for (const j of [0,1,2]) {
      const arm = .46 + j * .454, z = .19 + j * .258;
      wf(w1,[arm*side,-.131,z],[(arm+.094)*side,-.154,z-.21],
        [(arm+.306)*side,-.139,z-.56],.067,.161,.009,.046,colBannerFinial,.052);
    }

    // Stage 2: Mid wing (carpometacarpus wing-bow, sculpted alula, greater coverts, 5 inner primaries)
    const w2 = J(`awing_${tag}2`, w1.key, [1.72 * side, -0.14, 1.05]);
    A(w2, t => trs([0, 0, 0], 1, side * (-5 + 12.5 * Math.sin(tau * 3 * t - 0.76)), Y));
    sweep(w2, [[0, 0, 0, 0.15, 0.09], [0.64 * side, 0.02, 0.34, 0.12, 0.075], [1.26 * side, 0.08, 0.62, 0.09, 0.06]], colGoldFire, 0.080, Y);
    // Crisp sculpted alula thumb-plumes bursting off the wrist
    wf(w2, [0.12 * side, -0.08, 0.10], [0.42 * side, -0.10, 0.44], [0.76 * side, -0.06, 0.72], 0.075, 0.10, 0.022, 0.03, colGoldFire, 0.064);
    wf(w2, [0.22 * side, -0.06, 0.12], [0.56 * side, -0.06, 0.38], [0.92 * side, -0.02, 0.56], 0.068, 0.09, 0.020, 0.028, colSecondary, 0.068);
    for (let i = 0; i < 5; i++) {
      const f = i / 4;
      const bx = (0.14 + f * 1.04) * side;
      const bz = 0.06 + f * 0.50;
      wf(w2, [bx, 0.02, bz], [bx + 0.46 * side, 0.08, bz - 0.36], [bx + 0.90 * side, 0.16, bz - 0.76], 0.12, 0.16, 0.036, 0.034, colCovert, 0.088);
      wf(w2, [bx + 0.04 * side, 0.08, bz - 0.04], [bx + (0.62 + f * 0.18) * side, 0.14, bz - 0.62 + f * 0.18], [bx + (1.22 + f * 0.24) * side, 0.22, bz - 1.24 + f * 0.42], 0.13, 0.175, 0.034, 0.032, i > 2 ? colPrimary : colSecondary, 0.092);
    }

    // Stage 3: the primary feathers separate into six curling tongues of flame.
    const w3 = J(`awing_${tag}3`, w2.key, [1.25 * side, 0.08, 0.62]);
    A(w3, t => trs([0, 0, 0], 1, side * (4.5 + 15 * Math.sin(tau * 3 * t - 1.57)), Y));
    const prims = [
      [[0.00, -0.02, 0.06], [0.62, 0.04, 0.68], [1.14, 0.14, 1.10]],
      [[0.04, 0.00, 0.01], [0.78, 0.05, 0.54], [1.44, 0.14, 0.90]],
      [[0.04, 0.02, -0.04], [0.84, 0.06, 0.32], [1.52, 0.14, 0.50]],
      [[0.02, 0.04, -0.10], [0.80, 0.07, 0.06], [1.44, 0.14, 0.06]],
      [[-0.02, 0.06, -0.16], [0.72, 0.08, -0.20], [1.28, 0.14, -0.38]],
      [[-0.08, 0.08, -0.22], [0.60, 0.09, -0.44], [1.06, 0.14, -0.80]]
    ];
    for (let i = 0; i < prims.length; i++) {
      const [p0, p1, p2] = prims[i];
      const p=(a,b,c,r,d)=>[a*side,b,c,r,d];
      const tip = [1.15,1.32,1.21,1.09,1.23,1.14][i];
      const [x,y,z] = p2;
      const fire = p(x*tip,y+.14,z*tip+(i%2===0?.26:.106),.012,.011);
      sweep(w3,[p(...p0,.084,.051),p(...p1,.174,.068),
        p(x*.942,y,z-.063,.121,.045),fire],colPrimary,.071,Y);
      if(i%2===0) {
        const streak=p(x*.948,y-.053,z-.062,.035,.023);
        sweep(w3,[p(...p0,.034,.018),p(p1[0],p1[1]-.076,p1[2],.047,.032),
          streak,fire],colGoldFire,.066,Y);
        bead(w3,fire.slice(0,3),.048,'ffbd4e',.84);
      }
    }
    // The quill curls over first, the sparks in its wake follow a beat later.
    const sparks = J(`embers_${tag}`, w3.key, [1.25*side,.12,.29]);
    A(sparks,t=>trs([0,0,0],1,side*14*Math.sin(tau*3*t-2.11),Y));
    for (let i=0; i<3; i++) {
      const x=.1+.21*i, z=.27-.38*i;
      sweep(sparks,[[0,0,z,.042],[side*x,.05,z+.04,.061],
        [side*(x+.31),.24,z+.26,.036],[side*(x+.54),.39,z+.28,.008]],
      (_,t)=>t<.31?'ea421b':t<.59?'ffd54a':'fff9b3',.07,Y);
      bead(sparks,[side*(x+.62),.41,z+.27],.038,'ffba31',.88);
    }
  };
  buildWing(-1, 'l');
  buildWing(1, 'r');

  // === ADULT TRAILING FLAME-SHAPED BANNER TAIL (FLOWING DOWN & LEFT OF SHOT, -X, -Z) ===
  const atailD = J('atail_d', abody.key, [-0.12, 0.68, -0.52]);
  D(atailD, [
    [0, trs([0, 0, 0], 0.25)], [0.2, trs([0, 0, 0], 0.25)],
    [0.52, trs([0, 0, 0], 0.72)], [0.85, trs([0, 0, 0], 1.05)], [1, trs()]
  ]);
  bead(atailD, [-0.12, -0.06, 0.06], 0.08, '6cc4ae', 0.35);

  // Tail Segment 1: Layered upper coverts & sweeping ribbon roots
  const atail1 = J('atail1', atailD.key);
  A(atail1, t => trs([0, 0, 0], 1, 3.5 + 5.7 * Math.sin(tau * 3 * t - 0.50), Y));
  for (let i = 0; i < 5; i++) {
    const u = (i - 2) / 2;
    wf(atail1, [0.06, 0.02 + u * 0.04, 0.10 + u * 0.08], [-0.52, 0.04 + u * 0.06, -0.06 + u * 0.14], [-1.06, 0.10 + u * 0.08, -0.28 + u * 0.22], 0.14, 0.18, 0.042, 0.036, i % 2 === 0 ? colCovert : colSecondary, 0.072);
    sweep(atail1, [
      [0.06, 0.04 + u * 0.04, 0.02 + u * 0.05, 0.12, 0.036],
      [-0.58, 0.02 + u * 0.05, -0.18 + u * 0.12, 0.15, 0.034],
      [-1.20, 0.02 + u * 0.06, -0.42 + u * 0.20, 0.16, 0.032]
    ], colBannerMid, 0.076, Y);
  }

  // Tail Segment 2: Undulating mid-banners + upper & lower flame-spade finials
  const atail2 = J('atail2', atail1.key, [-1.18, 0.02, -0.42]);
  A(atail2, t => trs([0, 0, 0], 1, 9.0 * Math.sin(tau * 3 * t - 1.25), Y));
  // Upper-outer & lower-inner mid-length flame-banner finials with jade ocelli
  sweep(atail2, [
    [0.02, 0.08, 0.20, 0.14, 0.032], [-0.56, 0.00, 0.10, 0.17, 0.030],
    [-1.14, -0.10, -0.04, 0.30, 0.032], [-1.52, -0.16, -0.02, 0.18, 0.026], [-1.78, -0.20, 0.12, 0.026, 0.018]
  ], colBannerFinial, 0.064, Y);
  bead(atail2, [-1.18, -0.12, -0.04], 0.065, '88e6cc', 0.48);
  sweep(atail2, [
    [0.02, -0.06, -0.20, 0.13, 0.032], [-0.52, -0.12, -0.48, 0.16, 0.030],
    [-1.04, -0.18, -0.78, 0.28, 0.030], [-1.34, -0.22, -0.84, 0.16, 0.024], [-1.56, -0.24, -0.72, 0.024, 0.016]
  ], colBannerFinial, 0.064, Y);
  bead(atail2, [-1.06, -0.20, -0.78], 0.060, '88e6cc', 0.45);
  // Central 3 long ribbons continuing into segment 3
  for (const [oy, oz, ey, ez] of [[0.04, 0.10, -0.12, -0.54], [0.00, 0.00, -0.16, -0.68], [-0.04, -0.10, -0.20, -0.82]]) {
    sweep(atail2, [
      [0.02, oy, oz, 0.16, 0.032], [-0.72, (oy + ey) * 0.5, (oz + ez) * 0.5 + 0.08, 0.18, 0.030], [-1.44, ey, ez, 0.17, 0.030]
    ], colBannerMid, 0.074, Y);
  }

  // Tail Segment 3: 3 Grand Imperial Flame-Shaped Banner Finials curling gracefully LEFT & DOWN (z > 0.4)
  const atail3 = J('atail3', atail2.key, [-1.42, -0.16, -0.68]);
  A(atail3, t => trs([0, 0, 0], 1, 12.0 * Math.sin(tau * 3 * t - 2.05), Y));
  // Upper-long imperial flame banner
  sweep(atail3, [
    [0.04, 0.04, 0.14, 0.16, 0.030], [-0.56, -0.04, 0.02, 0.21, 0.030],
    [-1.14, -0.12, -0.02, 0.34, 0.032], [-1.52, -0.18, 0.10, 0.19, 0.024], [-1.82, -0.22, 0.30, 0.026, 0.016]
  ], colBannerFinial, 0.062, Y);
  bead(atail3, [-1.14, -0.14, -0.02], 0.072, '88e6cc', 0.52);
  // Central Sovereign Grand Flame-Spade Banner (longest, boldest phoenix ocellus)
  sweep(atail3, [
    [0.04, 0.00, 0.00, 0.18, 0.032], [-0.62, -0.08, -0.20, 0.24, 0.032],
    [-1.26, -0.18, -0.32, 0.42, 0.034], [-1.68, -0.24, -0.24, 0.22, 0.026], [-2.02, -0.28, -0.02, 0.028, 0.018]
  ], colBannerFinial, 0.060, Y);
  bead(atail3, [-1.26, -0.20, -0.32], 0.088, '94f0d8', 0.6);
  // Lower-long silk flame banner (gracefully above ground)
  sweep(atail3, [
    [0.04, -0.04, -0.14, 0.15, 0.030], [-0.54, -0.10, -0.34, 0.19, 0.028],
    [-1.08, -0.18, -0.44, 0.31, 0.030], [-1.42, -0.22, -0.38, 0.16, 0.022], [-1.68, -0.25, -0.20, 0.024, 0.016]
  ], colBannerFinial, 0.064, Y);
  bead(atail3, [-1.08, -0.20, -0.44], 0.066, '88e6cc', 0.48);

  for (const [dy,dz,reach] of [[-.16,.27,.77],[-.29,-.07,1.11],[-.34,-.2,.58]]) {
    const x=-1.61;
    sweep(atail3,[[x,dy,dz-.12,.031],[x-.19,dy,dz,.068],
      [x-reach*.7,dy+.19,dz+.33,.036],[x-reach,dy+.42,dz+.28,.007]],
    (_,t)=>t<.27?'ff811e':t<.61?'ffe16a':'fff9bb',.063,Y);
    bead(atail3,[x-reach-.12,dy+.45,dz+.26],.032,'ffbc4b',.84);
  }

  // Twin golden streamers float over the larger tail plumes.
  const arib1 = J('arib1', atail1.key, [-0.42, -0.04, 0.14]);
  A(arib1, t => trs([0, 0, 0], 1, 8.5 * Math.sin(tau * 3 * t - 0.90), Y));
  sweep(arib1, [[0, 0, 0, 0.046, 0.026], [-0.74, -0.06, 0.14, 0.040, 0.024], [-1.48, -0.10, 0.12, 0.042, 0.024]], colGoldFire, 0.056, Y);
  sweep(arib1, [[0, 0.06, -0.06, 0.042, 0.024], [-0.70, 0.02, -0.06, 0.038, 0.022], [-1.44, -0.04, -0.18, 0.040, 0.022]], colGoldFire, 0.056, Y);

  const arib2 = J('arib2', arib1.key, [-1.46, -0.10, 0.10]);
  A(arib2, t => trs([0, 0, 0], 1, 12.5 * Math.sin(tau * 3 * t - 1.75), Y));
  sweep(arib2, [
    [0.02, 0.00, 0.02, 0.044, 0.024], [-0.62, -0.04, 0.06, 0.095, 0.026],
    [-1.16, -0.10, 0.18, 0.27, 0.028], [-1.52, -0.14, 0.34, 0.14, 0.022], [-1.76, -0.16, 0.54, 0.024, 0.016]
  ], colRacket, 0.054, Y);
  bead(arib2, [-1.16, -0.12, 0.18], 0.068, '94f0d8', 0.58);
  sweep(arib2, [
    [0.04, 0.06, -0.28, 0.042, 0.022], [-0.56, 0.00, -0.34, 0.088, 0.024],
    [-1.08, -0.06, -0.28, 0.24, 0.026], [-1.42, -0.10, -0.12, 0.12, 0.020], [-1.62, -0.12, 0.06, 0.022, 0.014]
  ], colRacket, 0.054, Y);
  bead(arib2, [-1.08, -0.08, -0.28], 0.062, '88e6cc', 0.52);
}
