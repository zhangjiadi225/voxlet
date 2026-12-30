import {sweep, loft, trs, bead, tau, tint} from '../../surface.mjs';

export function bifang(scene, pet, index) {
  const id = s => `${pet.id}_${s}`;
  const yaw = pet.yaw ?? 0;
  const u = (x, y, z) => { const l = Math.hypot(x, y, z) || 1; return [x / l, y / l, z / l]; };
  const AX = [1, 0, 0], AY = [0, 1, 0], AZ = [0, 0, 1];
  const step = (v, n) => Math.floor(v * n) / n;

  const hopZ = t => Math.pow(0.5 - 0.5 * Math.cos(t * tau * 4), 2) * (0.14 + 0.1 * (0.5 - 0.5 * Math.cos(t * tau * 2)));
  const bRoll = t => 4.2 * Math.sin(t * tau * 2);
  const bStretch = t => Math.pow(0.5 - 0.5 * Math.cos(t * tau * 4), 2);
  const aBreathe = t => .127 * Math.sin(t * tau * 3 - .94);
  const aNeckDeg = t => 2.8 * Math.sin(t * tau * 2 - 0.5);

  const root = scene.joint(pet.id, 'shore', pet.at);
  root.drive(pet.id, [
    [0, trs([0,0,0], 1, yaw)],
    [.2, trs([0,0,0], 1, yaw - 6)],
    [.35, trs([-.087,-.18,0], 1, yaw - 17)],
    [.52, trs([-.39,-.39,0], .98, yaw - 9)],
    [.8, trs([-.84,-.58,0], .924, yaw - 3)],
    [1, trs([-.88,-.56,0], .909, yaw - 2)],
  ]);
  bead(root, [0, 0, 0.03], 0.024, 'c8281e');

  const cBabyBody = ([x, y, z], t) => {
    const ax = Math.abs(x);
    const bibW = 0.44 * Math.sin(Math.max(0, Math.min(1, (z - 0.16) / 0.98)) * Math.PI);
    if (y < -0.22 && z > 0.18 && z < 1.12 && ax < bibW) {
      return tint(z < 0.34 ? 'e4ece6' : 'f7f3e8', 0.94 + 0.08 * (1 - ax / (bibW + 0.05)));
    }
    const sc = 0.92 + 0.13 * step(0.5 + 0.5 * Math.sin(z * 17 + ax * 6), 4);
    const base = t > 0.72 ? '58d2c3' : t < 0.22 ? '1e817e' : '34b5a7';
    return tint(base, sc * (y < 0 ? 1.05 : 0.93));
  };

  const cFlame = ([, , z], t) => {
    const base = t < 0.24 ? 'c2231b' : t < 0.62 ? 'f03f22' : t < 0.85 ? 'fb7e28' : 'ffd052';
    return tint(base, 0.92 + 0.16 * step(0.5 + 0.5 * Math.sin(t * 16 + z * 8), 3));
  };

  const cGroundFlame = ([, , ], t) => {
    const base = t < 0.22 ? 'ffe076' : t < 0.56 ? 'f85e22' : t < 0.82 ? 'dd2c1e' : 'a81a16';
    return tint(base, 0.96 + 0.14 * (1 - t));
  };

  const cPeacock = ([, y, z], t) => {
    const rib = 0.88 + 0.18 * step(0.5 + 0.5 * Math.sin(t * 20 + z * 5), 4);
    const base = t < 0.26 ? '0f5d66' : t < 0.68 ? '22a9a4' : t < 0.88 ? '4dd5c6' : '8eece0';
    return tint(base, rib * (y < 0 ? 1.05 : 0.94));
  };

  const cPrimary = ([, y, z], t, cos) => {
    if (t < 0.15) return tint(t < 0.08 ? 'd8321f' : '4f2424', 0.95 + 0.1 * t);
    if (cos > 0.66 && t < 0.86) return tint('1d6370', 0.92 + 0.15 * (1 - t));
    return tint(t > 0.84 ? '0f131b' : '171d27', 0.9 + 0.14 * step(0.5 + 0.5 * Math.sin(t * 22 + z * 4), 3) * (y < 0 ? 1.06 : 0.95));
  };

  const cAdultTorso = ([x, y, z], t) => {
    const ax = Math.abs(x);
    const sc = 0.9 + 0.16 * step(0.5 + 0.5 * Math.sin(y * 11 + z * 9 + ax * 4), 4);
    if (y < -0.45 && z > 2.65 && ax < 0.26) return tint('72dfd0', sc * 1.06);
    const base = z > 3.2 ? '1c8b8d' : z < 2.58 ? '0d4d58' : '15747b';
    return tint(base, sc * (t < 0.35 ? 1.05 : 0.96));
  };

  const cBill = ([, , z], t) => {
    if (t > 0.68) return tint(t > 0.88 ? 'fff8e6' : 'f4e8ce', 0.96 + 0.08 * (z > -0.05 ? 1 : 0));
    if (t > 0.61) return tint('6c8385', 0.95);
    return tint(z > -0.02 ? '262e3c' : '151a23', 0.92 + 0.14 * (1 - t));
  };

  // Keep the face target at the neck tip while both plumages overlap.
  // The parent stays on the hearth so the flames do not rise with the toes.
  const molt = [
    // input, face Y/Z, chick body/head scales, crane body/head scales
    [0, -.18, 2.02, 1, 1, .008, .008],
    [.2, -.19, 1.84, .93, 1.04, .008, .008],
    [.3, -.19, 2.17, .903, .94, .22, .33],
    [.35, -.22, 2.48, .653, .76, .364, .81],
    [.378, -.302, 2.706, .347, .572, .408, 1.182],
    [.399, -.345, 2.87, .109, .244, .435, 1.26],
    [.43, -.42, 3.04, .008, .008, .465, 1.145],
    [.48, -.47, 3.27, .008, .008, .512, .97],
    [.54, -.55, 3.69, .008, .008, .59, .91],
    [.72, -.78, 5.22, .008, .008, .85, 1.06],
    [.85, -.935, 6.25, .008, .008, 1.015, 1.22],
    [1, -.92, 5.97, .008, .008, 1, 1.17],
  ];
  const head = scene.joint(id('head'), root.key);
  head.drive(pet.id, molt.map(([t,y,z]) => [t,trs([0,y,z])]));
  bead(head, [0, 0, 0], 0.048, 'f03a22', 0.5);

  const bHeadEvo = scene.joint(id('b_head_evo'), head.key);
  bHeadEvo.drive(pet.id, molt.map(([t,,,,scale]) => [t,trs([0,0,0],scale)]));
  bead(bHeadEvo, [0, 0, 0], 0.03, '34b5a7');

  const bHead = scene.joint(id('b_head'), bHeadEvo.key, [0, 0, 0]);
  bHead.animate(80, t => {
    const h = hopZ(t), st = bStretch(t), sx = 1 - 0.04 * st, sz = 1 + 0.06 * st;
    const r = bRoll(t) * Math.PI / 180;
    const dx = 1.52 * sz * Math.sin(r), dy = -0.18 * (sx - 1), dz = h + 1.52 * (sz * Math.cos(r) - 1);
    return trs([dx, dy, dz], 1, bRoll(t) * 1.35 + 6 * Math.sin(t * tau * 2), AY);
  });
  loft(bHead, [
    [-0.36, 0.24, 0.24, 0.02], [-0.22, 0.45, 0.43, -0.02], [-0.04, 0.53, 0.49, -0.04],
    [0.14, 0.48, 0.47, -0.02], [0.30, 0.39, 0.41, 0.02], [0.44, 0.16, 0.18, 0.04],
  ], ([x, y, z], t) => {
    if (y < -0.34 && z < -0.16 && Math.abs(x) < 0.26) return tint('f5f0e4', 0.98);
    if (y < -0.32 && z > -0.02 && z < 0.22 && Math.abs(x) < 0.38) return tint('63dccb', 1.03);
    return tint(t > 0.7 ? '5ed8c8' : '34b5a7', 0.93 + 0.1 * step(0.5 + 0.5 * Math.sin(z * 18 + Math.abs(x) * 8), 3));
  }, 0.052);
  for (const s of [-1, 1]) {
    sweep(bHead, [
      [s * 0.44, -0.14, -0.12, 0.08, 0.07], [s * 0.54, -0.12, -0.10, 0.065, 0.055], [s * 0.62, -0.06, -0.05, 0.022, 0.02],
    ], (_, t) => tint(t > 0.5 ? '87ece0' : '45c6b7', 1.02), 0.046, AY);
    sweep(bHead, [
      [s * 0.18, -0.45, 0.17, 0.024, 0.024], [s * 0.28, -0.44, 0.18, 0.028, 0.028], [s * 0.38, -0.38, 0.21, 0.015, 0.015],
    ], 'e43a24', 0.038, AY);
    bead(bHead, [s * 0.245, -0.445, 0.085], 0.102, '10141d');
    bead(bHead, [s * 0.215, -0.528, 0.125], 0.034, 'ffffff', 0.65);
    bHead.dot([s * 0.275, -0.522, 0.052], u(s * 0.36, -0.92, -0.14), 0.018, 'd8f8f2');
    for (const [fx, fy, fz, fr] of [[0.34, -0.455, -0.025, 0.032], [0.415, -0.415, -0.055, 0.028], [0.365, -0.445, -0.095, 0.024]]) {
      bHead.dot([s * fx, fy, fz], u(s * 0.62, -0.76, -0.12), fr, 'f5947c');
    }
  }
  const cBabyBeak = ([, , z], t) => tint(t > 0.72 ? 'fff5cf' : z > -0.01 ? 'f8dc86' : 'edb954', 0.96 + 0.08 * (1 - t));
  sweep(bHead, [
    [0, -0.44, 0.035, 0.085, 0.125], [0, -0.62, 0.015, 0.072, 0.098], [0, -0.78, -0.03, 0.04, 0.048], [0, -0.87, -0.072, 0.014, 0.016],
  ], cBabyBeak, 0.038, AX);
  sweep(bHead, [
    [0, -0.44, -0.042, 0.062, 0.096], [0, -0.60, -0.06, 0.048, 0.072], [0, -0.75, -0.072, 0.024, 0.03], [0, -0.81, -0.072, 0.012, 0.014],
  ], cBabyBeak, 0.038, AX);

  const bCrest = scene.joint(id('b_crest'), bHead.key, [0, 0.04, 0.43]);
  bCrest.animate(80, t => trs([0, 0, 0], 1, -4 + 11 * Math.sin(t * tau * 4 - 0.6), AX));
  sweep(bCrest, [
    [0, -0.04, -0.02, 0.068, 0.052], [0, 0.02, 0.16, 0.082, 0.054], [0, 0.10, 0.34, 0.052, 0.034], [0, 0.18, 0.45, 0.014, 0.014],
  ], cFlame, 0.04, AX);
  for (const s of [-1, 1]) {
    sweep(bCrest, [
      [s * 0.05, 0, -0.02, 0.052, 0.042], [s * 0.12, 0.08, 0.14, 0.058, 0.038], [s * 0.18, 0.18, 0.28, 0.034, 0.024], [s * 0.22, 0.24, 0.35, 0.012, 0.012],
    ], cFlame, 0.04, AX);
  }
  bead(bCrest, [0, -0.06, 0.04], 0.042, 'ff5228', 0.6);

  // --- Adult head & flaring red crest ---
  const aHeadEvo = scene.joint(id('a_head_evo'), head.key, [0, 0, 0]);
  aHeadEvo.drive(pet.id, molt.map(([t,,,,,,scale]) => [t,trs([0,0,0],scale)]));
  bead(aHeadEvo, [0, 0, 0], 0.03, 'd93220');

  const aHead = scene.joint(id('a_head'), aHeadEvo.key, [0, 0, 0]);
  aHead.animate(80, t => {
    const a = aNeckDeg(t) * Math.PI / 180, ly = -0.34, lz = 2.11;
    const dy = (ly * Math.cos(a) - lz * Math.sin(a)) - ly;
    const dz = (ly * Math.sin(a) + lz * Math.cos(a)) - lz + aBreathe(t);
    return trs([0, dy, dz], 1, 20 + 7 * Math.sin(t * tau), AZ);
  });
  sweep(aHead, [
    [0, 0.34, 0.02, 0.13, 0.12], [0, 0.14, 0.12, 0.19, 0.17], [0, -0.08, 0.09, 0.17, 0.15], [0, -0.28, 0.01, 0.11, 0.09],
  ], ([, , z], t) => tint(z > 0.14 ? '187f85' : t > 0.7 ? '5ed5c6' : '27a8a3', 0.94 + 0.1 * (1 - t)), 0.042, AX);
  sweep(aHead, [
    [0, 0.04, -0.18, 0.14, 0.13], [0, -0.08, -0.08, 0.12, 0.11], [0, -0.26, -0.04, 0.08, 0.07],
  ], '74dfd0', 0.044, AX);
  for (const s of [-1, 1]) {
    sweep(aHead, [
      [s * 0.07, -0.26, 0.04, 0.042, 0.046], [s * 0.145, -0.12, 0.08, 0.052, 0.076],
      [s * 0.185, 0.08, 0.13, 0.046, 0.068], [s * 0.235, 0.32, 0.18, 0.03, 0.042], [s * 0.265, 0.50, 0.22, 0.012, 0.015],
    ], ([, , z], t) => tint(t < 0.25 ? 'ba2219' : z > 0.13 ? 'f24324' : 'df2f1d', 0.95 + 0.12 * t), 0.038, AZ);
    sweep(aHead, [
      [s * 0.13, -0.16, 0.145, 0.022, 0.022], [s * 0.175, -0.02, 0.16, 0.024, 0.024], [s * 0.22, 0.18, 0.185, 0.014, 0.014],
    ], '141922', 0.038, AZ);
    sweep(aHead, [
      [s * 0.13, -0.04, -0.06, 0.048, 0.038], [s * 0.19, 0.16, -0.05, 0.042, 0.032], [s * 0.24, 0.36, -0.01, 0.015, 0.014],
    ], cPeacock, 0.044, AZ);
    bead(aHead, [s * .184, -.095, .074], .061, 'ffbe32', .55);
    bead(aHead, [s * .212, -.132, .071], .034, '0b0e14');
    aHead.dot([s * .234, -.152, .093], u(s * .8, -.5, .3), .019, 'fffef5');
  }
  bead(aHead, [0, -0.16, 0.185], 0.044, 'ff3e22', 0.8);
  sweep(aHead, [
    [0, -0.24, 0.035, 0.062, 0.072], [0, -0.60, 0.015, 0.048, 0.052], [0, -1.04, -0.035, 0.032, 0.033],
    [0, -1.36, -0.095, 0.02, 0.02], [0, -1.56, -0.145, 0.01, 0.01],
  ], cBill, 0.038, AX);
  sweep(aHead, [
    [0, -0.24, -0.032, 0.048, 0.058], [0, -0.58, -0.042, 0.036, 0.042], [0, -1.00, -0.072, 0.024, 0.026],
    [0, -1.32, -0.112, 0.015, 0.016], [0, -1.51, -0.146, 0.009, 0.009],
  ], cBill, 0.038, AX);

  const aCrest = scene.joint(id('a_crest'), aHead.key, [0, 0.06, 0.16]);
  aCrest.animate(80, t => trs([0, 0, 0], 1, 5 * Math.sin(t * tau * 3 - 0.8), AX));
  sweep(aCrest, [
    [0, -0.10, -0.02, 0.058, 0.038], [0, 0.04, 0.28, 0.082, 0.042], [0, 0.24, 0.58, 0.066, 0.032],
    [0, 0.44, 0.80, 0.038, 0.022], [0, 0.62, 0.88, 0.012, 0.012],
  ], cFlame, 0.044, AX);
  for (const s of [-1, 1]) {
    sweep(aCrest, [
      [s * 0.06, -0.04, -0.02, 0.05, 0.032], [s * 0.16, 0.14, 0.24, 0.066, 0.032],
      [s * 0.26, 0.38, 0.52, 0.05, 0.025], [s * 0.32, 0.62, 0.70, 0.026, 0.016], [s * 0.36, 0.78, 0.74, 0.01, 0.01],
    ], cFlame, 0.044, AX);
    sweep(aCrest, [
      [s * 0.11, 0.06, -0.04, 0.044, 0.028], [s * 0.24, 0.28, 0.14, 0.054, 0.028],
      [s * 0.36, 0.56, 0.30, 0.04, 0.022], [s * 0.42, 0.84, 0.42, 0.022, 0.014], [s * 0.46, 1.02, 0.38, 0.01, 0.01],
    ], cFlame, 0.044, AX);
    bead(aCrest, [s * 0.38, 0.84, 0.78], 0.026, 'ffbe38', 0.9);
  }
  bead(aCrest, [0, 0.68, 0.91], 0.03, 'ffd24c', 0.95);

  // --- Baby Bifang body, single red-orange leg (0.48), wings & tail ---
  const bEvo = scene.joint(id('b_evo'), root.key, [0, 0, 0]);
  bEvo.drive(pet.id, molt.map(([t,y,z,scale,,adult]) => {
    // Close the two rib cages around the same sternum before the long
    // neck clears the baby plumage. The one foot stays below both.
    const chest = Math.max(.82 * scale, 2.47 * adult);
    return [t,trs([0, y + Math.max(.18 * scale, .79 * adult), z - chest - 1.2 * scale],scale)];
  }));
  bead(bEvo, [0, 0, 1.2], 0.03, '34b5a7');

  const bHop = scene.joint(id('b_hop'), bEvo.key, [0, 0, 0]);
  bHop.animate(80, t => trs([0, 0, hopZ(t)]));
  const cBabyLeg = ([, , z], t) => tint(t > 0.75 ? 'f27032' : 'e64a22', 0.92 + 0.14 * step(0.5 + 0.5 * Math.sin(z * 48), 3));
  sweep(bHop, [
    [0, 0.02, 0.05, 0.072, 0.072], [0, 0.03, 0.20, 0.064, 0.064], [0, 0.02, 0.36, 0.068, 0.068], [0, 0, 0.52, 0.088, 0.088],
  ], cBabyLeg, 0.042, AX);
  for (const [tx, ty] of [[0, -0.34], [-0.21, -0.25], [0.21, -0.25], [0, 0.24]]) {
    sweep(bHop, [
      [0, 0.01, 0.045, 0.055, 0.044], [tx * 0.55, ty * 0.55, 0.04, 0.044, 0.038], [tx, ty, 0.034, 0.03, 0.03],
    ], cBabyLeg, 0.042, AZ);
    sweep(bHop, [
      [tx * 0.92, ty * 0.92, 0.036, 0.024, 0.024], [tx * 1.16, ty * 1.16, 0.024, 0.014, 0.014], [tx * 1.26, ty * 1.26, 0.012, 0.009, 0.009],
    ], 'f5d292', 0.038, AZ);
  }

  const bBody = scene.joint(id('b_body'), bHop.key, [0, 0, 0.50]);
  bBody.animate(80, t => {
    const st = bStretch(t);
    return trs([0, 0, 0], [1 - 0.04 * st, 1 - 0.04 * st, 1 + 0.06 * st], bRoll(t), AY);
  });
  loft(bBody, [
    [-0.02, 0.16, 0.16, 0.02], [0.12, 0.42, 0.40, 0.01], [0.34, 0.62, 0.58, -0.04],
    [0.60, 0.66, 0.62, -0.08], [0.88, 0.58, 0.55, -0.10], [1.14, 0.42, 0.42, -0.13], [1.38, 0.30, 0.30, -0.16],
  ], cBabyBody, 0.07);
  loft(bBody, [
    [-0.04, 0.13, 0.13, 0.01], [0.06, 0.21, 0.21, 0.01], [0.18, 0.26, 0.25, 0], [0.28, 0.20, 0.20, 0],
  ], (_, t) => tint(t < 0.35 ? '6be0cf' : '2aa498', 0.96), 0.055);
  for (const [bz, bw, by, br] of [[0.96, 0.34, -0.58, 0.072], [0.74, 0.40, -0.66, 0.08], [0.50, 0.32, -0.64, 0.07]]) {
    sweep(bBody, [
      [-bw, by + 0.16, bz + 0.12, br * 0.65, 0.036], [-bw * 0.5, by + 0.04, bz, br, 0.046],
      [0, by, bz - 0.06, br * 1.12, 0.05], [bw * 0.5, by + 0.04, bz, br, 0.046], [bw, by + 0.16, bz + 0.12, br * 0.65, 0.036],
    ], (_, t) => tint(t > 0.2 && t < 0.8 ? 'f8f4ea' : 'e2eee8', 0.98), 0.052, AY);
  }
  sweep(bBody, [
    [-0.32, -0.34, 1.12, 0.04, 0.036], [-0.16, -0.49, 1.06, 0.05, 0.042],
    [0, -0.54, 1.04, 0.056, 0.045], [0.16, -0.49, 1.06, 0.05, 0.042], [0.32, -0.34, 1.12, 0.04, 0.036],
  ], cFlame, 0.042, AY);
  bead(bBody, [0, -0.585, 1.02], 0.042, 'ff5228', 0.55);

  const buildBabyWing = (j, s) => {
    sweep(j, [
      [0, 0, 0, 0.16, 0.09], [s * 0.22, 0.02, 0.06, 0.18, 0.08], [s * 0.44, 0.08, 0.08, 0.14, 0.055], [s * 0.56, 0.14, 0.04, 0.04, 0.024],
    ], (_, t) => tint(t > 0.65 ? '6be2d2' : '2fb2a5', 0.96 + 0.08 * t), 0.054, AY);
    for (let i = 0; i < 4; i++) {
      const f = i / 3, bx = s * (0.12 + 0.12 * i), bz = 0.04 - 0.06 * i, len = 0.46 - 0.06 * f;
      const ang = (0.18 - 0.36 * f);
      sweep(j, [
        [bx, 0.04, bz, 0.09, 0.032],
        [bx + s * len * 0.55 * Math.cos(ang), 0.09, bz + len * 0.55 * Math.sin(ang), 0.105, 0.03],
        [bx + s * len * Math.cos(ang), 0.15, bz + len * Math.sin(ang), 0.024, 0.016],
      ], (_, t) => tint(t > 0.72 && i < 2 ? 'f0522b' : t > 0.6 ? '7be6d8' : '229c94', 0.96), 0.054, AY);
    }
  };
  const bWingL = scene.joint(id('b_wing_l'), bBody.key, [-0.56, -0.02, 0.84]);
  bWingL.animate(80, t => trs([0, 0, 0], 1, 10 + (14 + 22 * bStretch(t)) * Math.sin(t * tau * 12), AY));
  buildBabyWing(bWingL, -1);

  const bWingR = scene.joint(id('b_wing_r'), bBody.key, [0.56, -0.02, 0.84]);
  bWingR.animate(80, t => trs([0, 0, 0], 1, -(10 + (14 + 22 * bStretch(t)) * Math.sin(t * tau * 12)), AY));
  buildBabyWing(bWingR, 1);

  const bTail = scene.joint(id('b_tail'), bBody.key, [0, 0.54, 0.60]);
  bTail.animate(80, t => trs([0, 0, 0], 1, 6 + 13 * Math.sin(t * tau * 4 - 0.5), AX));
  for (let i = -2; i <= 2; i++) {
    const a = i * 0.28, len = 0.48 - Math.abs(i) * 0.05;
    sweep(bTail, [
      [i * 0.04, 0, 0, 0.065, 0.04],
      [Math.sin(a) * len * 0.55, Math.cos(a) * len * 0.55, 0.14, 0.078, 0.036],
      [Math.sin(a) * len, Math.cos(a) * len, 0.28 - Math.abs(i) * 0.03, 0.022, 0.018],
    ], (_, t) => tint(i === 0 && t > 0.58 ? 'ec4324' : t > 0.65 ? '7be6d8' : '229894', 0.96), 0.052, AX);
  }

  const bSpark = scene.joint(id('b_spark'), bEvo.key, [0, 0, 0.08]);
  bSpark.animate(80, t => trs([0, 0, 0.03 * Math.sin(t * tau * 3)], 1, t * 360, AZ));
  for (let i = 0; i < 3; i++) {
    const a = i * tau / 3;
    bead(bSpark, [Math.cos(a) * 0.56, Math.sin(a) * 0.56, 0.12 + 0.08 * i], 0.036, i === 0 ? 'ffd04c' : 'f85c24', 0.9);
  }

  // --- Standing-with-toes-on-fire sacred flames & evolution vortex ---
  const evoFlameD = scene.joint(id('evo_flame_d'), root.key, [0, 0, 0.04]);
  evoFlameD.drive(pet.id, [
    [0, trs([0, 0, 0], 0.008)],
    [0.2, trs([0, 0, 0], 0.58)],
    [0.34, trs([0, 0, 0.12], 1.15)],
    [0.52, trs([0, 0, 0.28], 1.48)],
    [0.85, trs([0, 0, 0.04], 1.16)],
    [1, trs([0, 0, 0], 1)],
  ]);
  loft(evoFlameD, [
    [-0.02, 0.42, 0.44, -0.06], [0.02, 0.72, 0.76, -0.06], [0.08, 0.58, 0.62, -0.06], [0.14, 0.34, 0.36, -0.06],
  ], (_, t) => tint(t > 0.6 ? 'ff942e' : 'c62218', 0.95 + 0.15 * t), 0.065);

  const evoFlameA = scene.joint(id('evo_flame_a'), evoFlameD.key, [0, 0, 0]);
  evoFlameA.animate(80, t => trs([0, 0, 0.02 * Math.sin(t * tau * 4)], [1 + 0.05 * Math.sin(t * tau * 3), 1 + 0.05 * Math.cos(t * tau * 3), 1 + 0.09 * Math.sin(t * tau * 4)], 8 * Math.sin(t * tau * 2), AZ));
  for (let i = 0; i < 8; i++) {
    const a = i * tau / 8 + 0.2, ca = Math.cos(a), sa = Math.sin(a), ref = [-sa, ca, 0];
    const h = 0.56 + (i % 2) * 0.24, r0 = 0.44 + (i % 3) * 0.08;
    const sw = (i % 2 ? 1 : -1) * 0.16;
    sweep(evoFlameA, [
      [ca * r0, sa * r0 - 0.06, 0, 0.055, 0.12],
      [ca * (r0 + 0.16) - sa * sw, sa * (r0 + 0.16) + ca * sw - 0.06, h * 0.36, 0.052, 0.14],
      [ca * (r0 + 0.06) + sa * sw * 0.8, sa * (r0 + 0.06) - ca * sw * 0.8 - 0.06, h * 0.72, 0.036, 0.095],
      [ca * (r0 + 0.12), sa * (r0 + 0.12) - 0.06, h, 0.012, 0.024],
    ], cGroundFlame, 0.052, ref);
    bead(evoFlameA, [ca * (r0 + 0.14), sa * (r0 + 0.14) - 0.06, h + 0.07], 0.028, 'ffce4a', 0.95);
  }

  // --- Adult Bifang: sacred one-legged fire crane ---
  const aEvo = scene.joint(id('a_evo'), root.key, [0, 0, 0]);
  aEvo.drive(pet.id, molt.map(([t,y,z,,,scale]) => [t,trs([
    0, y + .92 * scale, z - 5.36 * scale,
  ],scale)]));
  bead(aEvo, [0, 0, 2.8], 0.04, '15747b');

  // Fold the single foot beneath the breast, rotating around the hip.
  const aLeg = scene.joint(id('a_leg'), aEvo.key);
  aLeg.animate(80, t => {
    const angle = 6 + 6 * Math.sin(t * tau * 3 - 1.33);
    const q = angle * Math.PI / 180;
    return trs([0, 2.46 * Math.sin(q), 2.46 * (1 - Math.cos(q)) + aBreathe(t)], 1, angle, AX);
  });
  const cAdultLeg = ([, , z], t) => tint(t > 0.85 ? 'e03a22' : 'b82c1d', 0.88 + 0.2 * step(0.5 + 0.5 * Math.sin(z * 38), 3));
  sweep(aLeg, [
    [0, -.12, .9, .083], [0, .08, 1.05, .078], [0, .48, 1.298, .068],
    [0, .693, 1.52, .114], [0, .412, 1.805, .081], [0, .096, 2.13, .114], [0, 0, 2.48, .144],
  ], cAdultLeg, .05, AX);
  sweep(aLeg, [
    [0, .663, 1.52, .091, .051], [0, .86, 1.62, .104, .064], [0, 1.03, 1.675, .054, .026], [0, 1.25, 1.63, .015, .015],
  ], cFlame, .046, AX);
  loft(aLeg, [
    [1.98, 0.16, 0.17, 0.04], [2.14, 0.26, 0.27, 0.02], [2.32, 0.31, 0.33, 0], [2.50, 0.29, 0.31, 0], [2.62, 0.22, 0.24, 0],
  ], ([, , z], t) => tint(t < 0.24 ? 'e43822' : t < 0.5 ? '2eb8ac' : '15787e', 0.92 + 0.12 * step(0.5 + 0.5 * Math.sin(z * 26), 3)), 0.062);
  for (const [tx, ty] of [[0, -.44], [-.28, -.35], [.28, -.35], [0, .255]]) {
    sweep(aLeg, [
      [0, -.11, .91, .077, .056], [tx*.53, -.11+ty*.6, .832, .055, .046],
      [tx, -.11+ty, .71, .036, .036],
    ], cAdultLeg, .044, AZ);
    sweep(aLeg, [
      [tx, -.11+ty, .73, .033, .03], [tx*1.05, -.11+ty*1.02, .65, .022, .02],
      [tx*.91, -.11+ty*.91, .593, .01, .01],
    ], 'ffd895', .042, AX);
    bead(aLeg, [tx*.77, -.11+ty*.8, .75], .041, 'ffa841', .57);
  }

  const aTorso = scene.joint(id('a_torso'), aEvo.key, [0, 0, 0]);
  aTorso.animate(80, t => trs([0, 0, aBreathe(t)]));
  sweep(aTorso, [
    [0, -0.80, 2.94, 0.30, 0.34], [0, -0.56, 2.74, 0.56, 0.58], [0, -0.10, 2.70, 0.60, 0.62],
    [0, 0.44, 2.82, 0.50, 0.54], [0, 0.96, 2.94, 0.36, 0.40], [0, 1.32, 3.00, 0.20, 0.24],
  ], cAdultTorso, 0.09, AX);
  for (let i = 0; i < 5; i++) {
    const f = i / 4, y0 = -0.34 + f * 0.96, z0 = 3.24 + (1 - Math.abs(f - 0.35)) * 0.14;
    sweep(aTorso, [
      [-0.50 + f * 0.10, y0, z0 - 0.10, 0.06, 0.14], [-0.26, y0 - 0.06, z0 + 0.06, 0.075, 0.17],
      [0, y0 - 0.08, z0 + 0.10, 0.085, 0.18], [0.26, y0 - 0.06, z0 + 0.06, 0.075, 0.17], [0.50 - f * 0.10, y0, z0 - 0.10, 0.06, 0.14],
    ], cPeacock, 0.075, AZ);
  }
  for (const s of [-1, 1]) {
    for (let i = 0; i < 3; i++) {
      const bz = 2.66 + i * 0.22, by = -0.68 + i * 0.18;
      sweep(aTorso, [
        [s * 0.14, by - 0.12, bz - 0.04, 0.042, 0.042], [s * 0.48, by + 0.18, bz + 0.08, 0.056, 0.045],
        [s * 0.56, by + 0.60, bz + 0.18, 0.048, 0.036], [s * 0.40, by + 0.98, bz + 0.24, 0.016, 0.016],
      ], cFlame, 0.052, AZ);
    }
  }
  loft(aTorso, [
    [3.04, 0.36, 0.36, -0.58], [3.18, 0.34, 0.34, -0.60], [3.34, 0.28, 0.28, -0.59], [3.46, 0.22, 0.22, -0.58],
  ], ([, y, z]) => tint(y < -0.78 ? 'f04422' : z > 3.3 ? '6edfd0' : '1c8b8e', 0.98), 0.055);
  aTorso.box([0, -0.84, 3.04], [0.10, 0.06, 0.14], '8ae8d8', 0.045, 0.15, 0);
  bead(aTorso, [0, -0.89, 3.04], 0.052, 'f23822', 0.7);

  // --- Tall slender S-shaped crane neck ---
  const aNeck = scene.joint(id('a_neck'), aEvo.key, [0, -0.58, 3.25]);
  aNeck.animate(80, t => trs([0, 0, aBreathe(t)], 1, aNeckDeg(t), AX));
  sweep(aNeck, [
    [0, 0.04, -0.06, 0.24, 0.23], [0, -0.16, 0.22, 0.19, 0.18], [0, -0.34, 0.56, 0.155, 0.145],
    [0, -0.18, 0.94, 0.132, 0.128], [0, 0.06, 1.30, 0.122, 0.118], [0, -0.02, 1.66, 0.124, 0.12],
    [0, -0.22, 1.96, 0.132, 0.128], [0, -0.34, 2.11, 0.145, 0.14],
  ], ([x, y, z], t) => {
    const throat = y < -0.28 + 0.28 * Math.sin(t * Math.PI);
    const base = Math.abs(x) < 0.055 && y > 0.02 ? '0e525d' : throat ? '6fe0d2' : t < 0.3 ? '188488' : '2bb3aa';
    return tint(base, 0.92 + 0.12 * step(0.5 + 0.5 * Math.sin(z * 18), 4));
  }, 0.055, AX);
  for (const [nz, ny, nr] of [[0.18, -0.12, 0.20], [0.46, -0.31, 0.17], [0.76, -0.25, 0.15]]) {
    sweep(aNeck, [
      [-nr, ny + 0.06, nz + 0.05, 0.036, 0.036], [-nr * 0.55, ny - 0.08, nz, 0.044, 0.04],
      [0, ny - 0.13, nz - 0.05, 0.05, 0.042], [nr * 0.55, ny - 0.08, nz, 0.044, 0.04], [nr, ny + 0.06, nz + 0.05, 0.036, 0.036],
    ], cFlame, 0.046, AY);
  }

  // --- Dramatic spread calligraphic wings (span ~7.76) ---
  const buildShoulder = (j, s) => {
    for (let i = 0; i < 2; i++) {
      sweep(j, [
        [0, -0.06 + i * 0.12, 0.06 - i * 0.08, 0.16, 0.07],
        [s * 0.26, -0.04 + i * 0.14, 0.16 - i * 0.10, 0.19, 0.065],
        [s * 0.52, 0.04 + i * 0.14, 0.14 - i * 0.12, 0.08, 0.036],
      ], i === 0 ? cPeacock : cFlame, 0.068, AY);
    }
  };
  const buildInnerWing = (j, s) => {
    sweep(j, [
      [0, 0, 0, 0.18, 0.13], [s * 0.48, -0.06, 0.34, 0.17, 0.12],
      [s * 1.04, 0.02, 0.68, 0.15, 0.10], [s * 1.58, 0.14, 0.86, 0.11, 0.08],
    ], (_, t) => tint(t > 0.5 ? '5ed8c8' : '1d9292', 0.96 + 0.1 * t), 0.09, AY);
    for (let i = 0; i < 5; i++) {
      const f = i / 4, bx = s * (0.18 + f * 1.24), bz = 0.12 + f * 0.68, by = -0.04 + f * 0.12;
      sweep(j, [
        [bx, by, bz, 0.13, 0.048], [bx + s * 0.22, by + 0.06, bz - 0.32, 0.16, 0.04], [bx + s * 0.36, by + 0.14, bz - 0.68, 0.03, 0.018],
      ], cPeacock, 0.068, AY);
    }
    for (let i = 0; i < 4; i++) {
      const f = i / 3, bx = s * (0.14 + f * 0.24), bz = 0.04 + f * 0.14, by = -0.07 + f * 0.04;
      sweep(j, [
        [bx, by, bz, 0.072, 0.042], [bx + s * (0.56 + f * 0.10), by - 0.01, bz + 0.24 - f * 0.18, 0.105, 0.04],
        [bx + s * (1.12 + f * 0.14), by + 0.05, bz + 0.46 - f * 0.42, 0.082, 0.032],
        [bx + s * (1.50 + f * 0.10), by + 0.12, bz + 0.56 - f * 0.58, 0.016, 0.014],
      ], cFlame, 0.055, AY);
    }
    for (let i = 0; i < 7; i++) {
      const f = i / 6, bx = s * (0.16 + f * 1.32), bz = 0.08 + f * 0.70, by = 0.02 + f * 0.10;
      const drop = 1.24 + 0.24 * Math.sin(f * Math.PI), reach = s * (0.16 + 0.26 * f);
      sweep(j, [
        [bx, by, bz, 0.14, 0.036], [bx + reach * 0.45, by + 0.10, bz - drop * 0.45, 0.175, 0.032],
        [bx + reach * 0.85, by + 0.20, bz - drop * 0.86, 0.135, 0.026], [bx + reach, by + 0.26, bz - drop, 0.018, 0.014],
      ], cPeacock, 0.065, AY);
    }
  };
  const buildOuterWing = (j, s) => {
    for (let i = 0; i < 4; i++) {
      const f = i / 3, ang = (0.48 - f * 0.82), len = 0.86 + 0.18 * Math.sin(f * Math.PI);
      sweep(j, [
        [0, -0.04 + f * 0.04, 0, 0.085, 0.038],
        [s * len * 0.52 * Math.cos(ang), 0.02 + f * 0.04, len * 0.52 * Math.sin(ang) + 0.06, 0.105, 0.034],
        [s * len * Math.cos(ang), 0.08 + f * 0.04, len * Math.sin(ang) + 0.10, 0.016, 0.014],
      ], cFlame, 0.055, AY);
    }
    const lens = [1.44, 1.72, 1.88, 1.84, 1.68, 1.50, 1.32];
    const degs = [42, 27, 13, -1, -16, -31, -45];
    for (let i = 0; i < 7; i++) {
      const a = degs[i] * Math.PI / 180, L = lens[i], lift = 0.14 + 0.07 * (1 - i / 6);
      sweep(j, [
        [s * 0.04, 0.02, -0.02 * i, 0.11, 0.032],
        [s * L * 0.42 * Math.cos(a), 0.06, L * 0.42 * Math.sin(a) + lift * 0.25, 0.145, 0.028],
        [s * L * 0.78 * Math.cos(a), 0.12, L * 0.78 * Math.sin(a) + lift * 0.72, 0.115, 0.024],
        [s * L * Math.cos(a), 0.18, L * Math.sin(a) + lift, 0.015, 0.012],
      ], cPrimary, 0.062, AY);
    }
  };
  const buildAlula = (j, s) => {
    for (let i = 0; i < 2; i++) {
      sweep(j, [
        [0, -0.04, 0.02, 0.065, 0.035], [s * (0.28 + i * 0.14), -0.08, 0.28 + i * 0.08, 0.075, 0.03],
        [s * (0.52 + i * 0.20), -0.06, 0.54 + i * 0.10, 0.016, 0.014],
      ], i === 0 ? cFlame : cPeacock, 0.054, AY);
    }
  };

  for (const [side, tag] of [[-1, 'l'], [1, 'r']]) {
    const wInD = scene.joint(id(`a_wing_in_${tag}_d`), aTorso.key, [side * 0.44, -0.08, 3.22]);
    wInD.drive(pet.id, [
      [0, trs([0, 0, 0], 1, side * 52, AY)],
      [0.2, trs([0, 0, 0], 1, side * 56, AY)],
      [0.52, trs([0, 0, 0], 1, side * 14, AY)],
      [0.85, trs([0, 0, 0], 1, -side * 10, AY)],
      [1, trs([0, 0, 0], 1, 0, AY)],
    ]);
    buildShoulder(wInD, side);

    const wIn = scene.joint(id(`a_wing_in_${tag}`), wInD.key, [0, 0, 0]);
    wIn.animate(80, t => trs([0, 0, 0], 1, side * (5.5 - 12.6 * Math.sin(t * tau * 3)), AY));
    buildInnerWing(wIn, side);

    const wOutD = scene.joint(id(`a_wing_out_${tag}_d`), wIn.key, [side * 1.58, 0.14, 0.86]);
    wOutD.drive(pet.id, [
      [0, trs([0, 0, 0], 1, side * 46, AY)],
      [0.2, trs([0, 0, 0], 1, side * 48, AY)],
      [0.52, trs([0, 0, 0], 1, side * 10, AY)],
      [0.85, trs([0, 0, 0], 1, -side * 12, AY)],
      [1, trs([0, 0, 0], 1, 0, AY)],
    ]);
    buildAlula(wOutD, side);

    const wOut = scene.joint(id(`a_wing_out_${tag}`), wOutD.key, [0, 0, 0]);
    wOut.animate(80, t => trs([0, 0, 0], 1, -side * 14.2 * Math.sin(t * tau * 3 - .95), AY));
    buildOuterWing(wOut, side);
  }

  // --- Lush crane bustle & fluttering calligraphic tail ---
  const aBustle = scene.joint(id('a_bustle'), aTorso.key, [0, 1.18, 3.04]);
  aBustle.animate(80, t => trs([0, 0, 0], 1, 5.5 * Math.sin(t * tau * 2 - 0.9), AX));
  for (let i = -3; i <= 3; i++) {
    const f = Math.abs(i) / 3, sx = i * 0.16, len = 1.05 - f * 0.22;
    sweep(aBustle, [
      [sx * 0.4, -0.06, 0.04, 0.075, 0.12],
      [sx * 0.9, len * 0.48, 0.16 - f * 0.08, 0.072, 0.14],
      [sx * 1.15, len * 0.95, -0.22 - f * 0.06, 0.048, 0.11],
      [sx * 1.22, len * 1.12, -0.52, 0.016, 0.032],
    ], (_, t) => t > 0.78 ? tint(Math.abs(i) <= 1 ? 'e83a22' : '151a24', 0.95) : cPeacock([0, 0, 0], t), 0.062, AX);
  }

  const aTailC = scene.joint(id('a_tail_c'), aBustle.key, [0, 0.26, -0.06]);
  aTailC.animate(80, t => trs([0, 0, 0], 1, 9.5 * Math.sin(t * tau * 3 - 1.2), AX));
  sweep(aTailC, [
    [0, 0, 0, 0.042, 0.15], [0, 0.56, -0.34, 0.038, 0.18], [0, 1.18, -0.68, 0.034, 0.16],
    [0, 1.66, -0.56, 0.026, 0.13], [0, 1.98, -0.32, 0.012, 0.026],
  ], (_, t) => t > 0.82 ? tint('141922', 0.96) : t > 0.68 ? cFlame([0, 0, 0], (t - 0.68) / 0.16) : cPeacock([0, 0, 0], t), 0.054, AX);
  sweep(aTailC, [
    [0, 0.12, 0.04, 0.024, 0.055], [0, 0.72, -0.26, 0.024, 0.062], [0, 1.38, -0.56, 0.02, 0.05], [0, 1.78, -0.44, 0.01, 0.016],
  ], cFlame, 0.05, AX);
  bead(aTailC, [0, 1.58, -0.54], 0.055, 'ffbf36', 0.65);

  const buildTailSide = (j, s) => {
    sweep(j, [
      [0, 0, 0, 0.038, 0.13], [s * 0.24, 0.48, -0.26, 0.034, 0.155],
      [s * 0.54, 1.06, -0.58, 0.03, 0.14], [s * 0.72, 1.54, -0.48, 0.024, 0.11], [s * 0.82, 1.78, -0.28, 0.012, 0.024],
    ], (_, t) => t > 0.76 ? cFlame([0, 0, 0], (t - 0.76) / 0.24) : cPeacock([0, 0, 0], t), 0.054, AX);
    sweep(j, [
      [s * 0.06, 0.04, -0.06, 0.034, 0.11], [s * 0.36, 0.46, -0.42, 0.03, 0.125],
      [s * 0.74, 0.96, -0.82, 0.024, 0.105], [s * 0.94, 1.34, -0.96, 0.012, 0.024],
    ], cPrimary, 0.056, AX);
    bead(j, [s * 0.68, 1.44, -0.46], 0.044, '5eead8', 0.5);
  };
  const aTailL = scene.joint(id('a_tail_l'), aBustle.key, [-0.20, 0.22, -0.08]);
  aTailL.animate(80, t => trs([0, 0, 0], 1, 11 * Math.sin(t * tau * 3 - 0.4), u(0.92, -0.39, 0)));
  buildTailSide(aTailL, -1);

  const aTailR = scene.joint(id('a_tail_r'), aBustle.key, [0.20, 0.22, -0.08]);
  aTailR.animate(80, t => trs([0, 0, 0], 1, 11 * Math.sin(t * tau * 3 - 2.0), u(0.92, 0.39, 0)));
  buildTailSide(aTailR, 1);

  const aHalo = scene.joint(id('a_halo_embers'), aEvo.key, [0, 0.10, 3.60]);
  aHalo.animate(80, t => trs([0, 0, 0.08 * Math.sin(t * tau * 2)], 1, t * 360, AZ));
  for (let i = 0; i < 8; i++) {
    const a = i * tau / 8, rad = 1.6 + (i % 2) * 1.15, hz = -0.35 + (i % 3) * 0.85;
    bead(aHalo, [Math.cos(a) * rad, Math.sin(a) * rad * 0.45, hz], 0.032 + (i % 2) * 0.016, i % 2 ? 'ffbe38' : 'f54422', 0.95);
  }
}
