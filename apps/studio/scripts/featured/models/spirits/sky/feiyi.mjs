import {sweep, loft, trs, bead, tau, tint} from '../../surface.mjs';

export function feiyi(scene, pet, index) {
  const yaw = pet.yaw ?? -29;
  const root = scene.joint(pet.id, 'shore', pet.at);
  bead(root, [0, 0, -.015], .014, '1c1518');
  root.drive(pet.id, [
    [0, trs([0, 0, 0], 1, yaw)],
    [.2, trs([0, 0, -.02], 1, yaw)],
    [.52, trs([0, 0, .14], 1, yaw + 8)],
    [.85, trs([0, 0, .18], 1, yaw - 5)],
    [1, trs([0, 0, 0], 1, yaw)],
  ]);

  const J = (k, p, o = [0, 0, 0]) => scene.joint(`${pet.id}_${k}`, p.key, o);
  const norm = (x, y, z) => { const l = Math.hypot(x, y, z) || 1; return [x / l, y / l, z / l]; };
  const pulse = (t, c, w) => {
    const d = Math.abs(t - c);
    return d < w ? Math.pow(Math.cos((d / w) * Math.PI * .5), 2) : 0;
  };
  const spineAt = (pts, t) => {
    const f = Math.max(0, Math.min(1, t)) * (pts.length - 1);
    const i = Math.min(pts.length - 2, f | 0), a = f - i, p = pts[i], q = pts[i + 1];
    return [
      p[0] + (q[0] - p[0]) * a, p[1] + (q[1] - p[1]) * a,
      p[2] + (q[2] - p[2]) * a, p[3] + (q[3] - p[3]) * a,
      (p[4] ?? p[3]) + ((q[4] ?? q[3]) - (p[4] ?? p[3])) * a,
    ];
  };

  const babyCol = (pts, isNeck = false) => ([x, y, z], t, cos, sin) => {
    const sp = spineAt(pts, t), r = isNeck ? sp[3] : sp[4];
    const v = (isNeck ? (y - sp[1]) : (z - sp[2])) / (r || .2);
    if (v < (isNeck ? -.18 : -.16)) {
      const band = Math.sin(t * (isNeck ? 38 : 96));
      return band > .56 ? tint('df925c', .94 + .08 * cos) : tint('f7e8cf', .93 + .09 * (1 + v * .3));
    }
    const ang = Math.atan2(sin, cos), u = t * (isNeck ? 22 : 64), w = ang * 3.8;
    const d = Math.sin(u + w) * Math.sin(u - w);
    const hi = .88 + .20 * Math.max(0, v);
    if (Math.abs(v) < .16 && d > .72) return tint('63d9c3', 1.04);
    if (d > .44) return tint('f7b448', hi);
    if (d < -.36) return tint('c4291b', hi * .95);
    return tint('f05f2e', hi);
  };

  const adultCol = (pts, isNeck = false) => ([x, y, z], t, cos, sin) => {
    const sp = spineAt(pts, t), r = isNeck ? sp[3] : sp[4];
    const v = (isNeck ? (y - sp[1]) : (z - sp[2])) / (r || .25);
    if (v < (isNeck ? -.16 : -.22)) {
      const band = Math.sin(t * (isNeck ? 48 : 112));
      if (band > .84) return tint('6b1918', .92);
      return band > .50 ? tint('c9853b', .96) : tint('f4dfbc', .95 + .07 * cos);
    }
    if (v > (isNeck ? .62 : .66)) {
      return Math.sin(t * (isNeck ? 42 : 90)) > .58 ? tint('f2c14e', 1.06) : tint('1f151b', .96);
    }
    const ang = Math.atan2(sin, cos), u = t * (isNeck ? 28 : 74), w = ang * 4.4;
    const d = Math.sin(u + w) * Math.sin(u - w);
    const hi = .86 + .24 * Math.max(0, v);
    if (v > .12 && v < .46 && d > .74) return tint('4fd1bc', 1.05);
    if (d > .50) return tint('f5c249', hi);
    if (d < -.42) return tint('5c1317', .92);
    return tint(d > .12 ? 'ef4622' : 'de2a1b', hi);
  };

  const flameCol = (inkTip = true) => (p, t, cos) => {
    const st = Math.floor(t * 5) * .2, b = t * .65 + st * .35;
    if (inkTip && t > .85) return tint('23151c', .94 + .10 * cos);
    if (b < .24) return tint('ffda5e', 1.08);
    if (b < .54) return Math.sin(t * 26 + cos * 3) > .58 ? tint('ffbe42', 1.04) : tint('f5531f', 1.02);
    return tint('cc2217', .92 + .14 * Math.abs(cos));
  };

  const frillCol = () => (p, t, cos) => {
    if (Math.abs(cos) < .20 && t < .76) return tint('fff0c4', 1.04);
    if (t < .24) return tint('fce092', 1.02);
    if (t < .72) return tint('f7a638', .96 + .10 * Math.sin(t * 18));
    return tint('e84323', .98);
  };

  const hornCol = () => (p, t, cos) => {
    if (t < .13) return tint('24161c', .95);
    if (t < .19) return tint('f2c350', 1.06);
    if (t < .68) return tint('e32b1c', .88 + .20 * Math.sin(t * 36) + .08 * cos);
    return tint('ffd65c', 1.04 + .06 * cos);
  };

  const wingCol = () => (p, t, cos) => {
    const edge = Math.abs(cos);
    if (t > .89 || (edge > .90 && t > .35)) return tint('20141b', .95);
    if (t > .78) return tint('9e1714', .96);
    if (t > .43 && t < .58 && edge < .26) return tint('5ae8d0', 1.08);
    if (t < .24) return tint('ffd34f', 1.06);
    if (Math.sin(cos * 9 + t * 11) > .62) return tint('ffbe3d', 1.04);
    return tint(t < .48 ? 'ff9929' : 'f0461e', .96 + .10 * (1 - edge));
  };

  const webBetween = (j, a, b, sp, sag = .06) => {
    const n = Math.min(a.length, b.length), mid = [];
    for (let i = 0; i < n; i++) {
      const f = i / (n - 1), p = a[i], q = b[i];
      let mx = (p[0] + q[0]) * .5, my = (p[1] + q[1]) * .5 + sag * Math.sin(f * Math.PI);
      let mz = (p[2] + q[2]) * .5;
      const d = Math.hypot(p[0] - q[0], p[1] - q[1], p[2] - q[2]);
      if (i === 0) {
        mx = (a[1][0] + b[1][0]) * .10; my = (a[1][1] + b[1][1]) * .10; mz = (a[1][2] + b[1][2]) * .10;
      } else if (i === n - 1) {
        mx *= .93; mz -= .05;
      }
      mid.push([mx, my, mz, Math.max(.045, d * .56 * (i === n - 1 ? .82 : 1)), .034]);
    }
    sweep(j, mid, wingCol(), sp, [0, 1, 0]);
  };

  // Shared pickable head root: smoothly tracks face center across evolution
  const headEvo = J('head_evo', root);
  bead(headEvo, [0, .04, 0], .02, 'a8231a');
  // Uncoil around the face, then grow the two tails from the same throat.
  // The two necks end at different rest heights. Solve their translations
  // from the current face position rather than interpolating separate paths.
  // t, face y/z, coil width/height, juvenile head, adult body, dragon head
  const phases = [
    [0, -.36, 2.08, 1, 1, 1, .01, .01],
    [.2, -.34, 1.98, 1.03, .947, 1.02, .01, .01],
    [.32, -.394, 2.276, .981, 1.054, .986, .188, .01],
    [.373, -.47, 2.472, .823, .978, .914, .376, .349],
    [.403, -.544, 2.615, .421, .602, .573, .524, .762],
    [.432, -.608, 2.771, .084, .119, .078, .586, .892],
    [.459, -.662, 2.907, .01, .01, .01, .628, .94],
    [.495, -.742, 3.09, .01, .01, .01, .695, .914],
    [.52, -.78, 3.18, .01, .01, .01, .727, .901],
    [.716, -1.073, 3.702, .01, .01, .01, .932, 1.007],
    [.85, -1.16, 3.96, .01, .01, .01, 1.03, 1.05],
    [1, -1.12, 3.72, .01, .01, .01, 1, 1],
  ].map(([t,y,z,sx,sz,baby,body,mask])=>({t,y,z,sx,sz,baby,body,mask}));
  headEvo.drive(pet.id, phases.map(({t,y,z})=>[t, trs([0,y,z])]));

  const head = J('head', headEvo);
  const headAxis = norm(.28, .88, .38);
  head.animate(80, t => {
    const ph = t * tau;
    return trs([Math.sin(ph) * .045, Math.cos(ph) * .018, Math.sin(ph * 2) * .024], 1, Math.sin(ph) * 8.2, headAxis);
  });
  // Shared luminous celadon-turquoise forehead gem & gold bezel
  bead(head, [0, -.43, .24], .072, '52f0d6', .95);
  bead(head, [0, -.46, .25], .040, '9effef', 1);
  head.box([0, -.43, .24], [.076, .054, .112], '3ec9b4', .036, .65, 45);
  sweep(head, [
    [-.095, -.39, .26, .024], [-.055, -.415, .17, .027], [0, -.425, .15, .030],
    [.055, -.415, .17, .027], [.095, -.39, .26, .024],
  ], 'f2c24e', .040, [0, 1, 0]);

  // ==================== BABY FEIYI ====================
  const bHead = J('b_head', head);
  bHead.drive(pet.id, phases.map(({t,baby})=>[t, trs([0,0,0],baby)]));
  loft(bHead, [
    [-.36, .16, .16, .02], [-.26, .34, .32, 0], [-.12, .47, .42, -.02],
    [.02, .48, .44, -.04], [.16, .42, .41, -.05], [.28, .33, .35, -.04],
    [.39, .20, .23, -.01], [.47, .05, .06, .02],
  ], ([x, y, z], t, cos) => {
    if (z < -.16 && y < -.04) return tint('f7e8cf', .96);
    if (z > .18 && Math.abs(x) < .15 && y < -.22) return tint('f7b448', 1.04);
    const sc = Math.sin(z * 26 + x * 16) * Math.sin(z * 26 - x * 16);
    return tint(sc > .45 ? 'f7b448' : sc < -.4 ? 'c4291b' : 'f05f2e', .92 + .14 * t);
  }, .048);
  sweep(bHead, [
    [0, -.18, -.08, .24, .14], [0, -.43, -.10, .20, .12],
    [0, -.57, -.12, .14, .09], [0, -.61, -.13, .07, .05],
  ], ([x, y, z], t) => tint(z < -.14 ? 'f7e8cf' : t > .6 ? 'f7a638' : 'f05f2e', 1.02), .044, [0, 0, 1]);
  sweep(bHead, [
    [0, -.14, -.23, .20, .08], [0, -.38, -.24, .16, .07], [0, -.51, -.23, .10, .05],
  ], 'f7e8cf', .046, [0, 0, 1]);
  // Baby central tiny crown flame tuft
  sweep(bHead, [
    [0, .02, .40, .065, .048], [0, .06, .54, .055, .040], [0, .11, .69, .022, .020],
  ], flameCol(false), .042, [0, 1, 0]);
  for (const s of [-1, 1]) {
    // Expressive big juvenile eyes + sculpted brows + nostrils + cute horn buds
    bead(bHead, [s * .26, -.40, .04], .125, '19111a');
    bHead.dot([s * .314, -.513, .012], norm(s * .42, -.88, -.22), .055, 'f5a832');
    bHead.dot([s * .240, -.516, .092], norm(s * .22, -.92, .32), .036, 'fffbf0');
    bHead.dot([s * .325, -.495, -.015], norm(s * .52, -.82, -.22), .018, 'fff2cf');
    bHead.dot([s * .095, -.575, -.065], norm(s * .45, -.86, .22), .024, '381012');
    sweep(bHead, [
      [s * .11, -.43, .14, .036, .028], [s * .26, -.45, .19, .044, .032], [s * .40, -.34, .12, .032, .024],
    ], 'c4291b', .040, [0, 1, 0]);
    sweep(bHead, [
      [s * .15, -.04, .36, .072, .064], [s * .22, .02, .52, .052, .046], [s * .26, .07, .66, .024, .022],
    ], (p, t) => tint(t > .55 ? 'ffd65c' : 'e84323', 1.03), .040, [0, 1, 0]);

    // Delicate fin-like amber cheek frills
    const lr = s < 0 ? 'l' : 'r';
    const frill = J(`b_frill_${lr}`, bHead, [s * .41, -.02, -.02]);
    frill.animate(80, t => trs([0, 0, 0], 1, s * (Math.sin(t * tau - .45 + (s > 0 ? .2 : 0)) * 7.5), [0, 0, 1]));
    const rays = [
      [[0, 0, .09, .055, .020], [s * .26, .08, .18, .085, .022], [s * .48, .18, .22, .055, .018], [s * .56, .22, .19, .020, .014]],
      [[0, 0, .02, .062, .022], [s * .30, .08, .04, .100, .024], [s * .54, .18, .02, .065, .018], [s * .62, .22, -.02, .020, .014]],
      [[0, 0, -.05, .055, .020], [s * .26, .06, -.10, .088, .022], [s * .46, .16, -.16, .055, .018], [s * .52, .20, -.20, .018, .014]],
      [[0, 0, -.11, .045, .018], [s * .20, .04, -.20, .068, .020], [s * .34, .12, -.28, .040, .016], [s * .38, .15, -.32, .016, .012]],
    ];
    for (const r of rays) sweep(frill, r, frillCol(), .042, [0, 1, 0]);
  }

  // Baby tiny flicking forked tongue
  const bTongue = J('b_tongue', bHead, [0, -.44, -.18]);
  bTongue.animate(80, t => {
    const ext = pulse(t, .28, .09) + pulse(t, .74, .08);
    const wig = Math.sin(t * tau * 14) * ext * 16;
    return trs([0, .18 - .36 * ext, -.02 * ext], [.7, .12 + .88 * ext, .7], wig, [1, 0, 0]);
  });
  sweep(bTongue, [[0, .06, 0, .026, .016], [0, -.12, -.01, .022, .014], [0, -.24, -.02, .018, .012]], 'f23d52', .038, [0, 0, 1]);
  for (const s of [-1, 1]) {
    sweep(bTongue, [[0, -.23, -.02, .015, .011], [s * .045, -.31, -.02, .012, .010], [s * .078, -.36, -.01, .009, .009]], 'd92638', .038, [0, 0, 1]);
  }

  // Baby coiled body, ascending neck & twin chubby tails with burning tips
  const bStage = J('b_stage', root);
  bead(bStage, [0, -.18, .95], .02, 'd94826');
  bStage.drive(pet.id, phases.map(({t,y,z,sx,sz,body})=>{
    // Once the twin tails branch out, the last coil closes inside the fork.
    const fork = Math.max(2.08*sz, 2.12*body + .27*sz);
    return [t, trs([0, y + Math.max(.36*sx, .94*body - .231), z - fork], [sx,sx,sz])];
  }));

  const bCoil = J('b_coil', bStage);
  bCoil.animate(80, t => {
    const ph = t * tau;
    return trs([Math.sin(ph) * .022, 0, 0], [1 + Math.sin(ph * 2) * .018, 1 + Math.sin(ph * 2) * .018, 1 - Math.sin(ph * 2) * .016], Math.sin(ph) * 2.8, [0, 0, 1]);
  });
  const bCoilPts = [
    [.44, .56, .22, .22, .20], [-.52, .66, .24, .27, .24], [-1.02, -.04, .26, .31, .26],
    [-.46, -.76, .27, .33, .27], [.36, -.76, .28, .33, .27], [.96, -.16, .28, .32, .27],
    [.82, .52, .40, .29, .26], [.18, .48, .60, .28, .25], [-.36, .12, .70, .27, .25],
    [-.04, -.18, .78, .26, .25],
  ];
  sweep(bCoil, bCoilPts, babyCol(bCoilPts, false), .068, [0, 0, 1]);
  sweep(bCoil, bCoilPts.slice(1).map((p, i) => [p[0], p[1], p[2] + p[4] * .88, .034, .068 + .024 * Math.sin(i * 1.6)]), flameCol(false), .062, [0, 0, 1]);

  // The short neck retracts into its coil as the long neck takes the load.
  // Its nod is still sampled independently and can be scrubbed in reverse.
  const shed = J('b_shed', bCoil, [-.04, -.18, .76]);
  bead(shed,[0,0,0],.014,'e38a43');
  shed.drive(pet.id, [
    [0, trs()], [.359, trs()], [.372, trs([0,0,0],.772,-14,[1,0,0])],
    [.382, trs([0,.042,0],.365,-46,[1,0,0])],
    [.391, trs([0,0,0],.01,-67,[1,0,0])], [1, trs([0,0,0],.01)],
  ]);
  const bNeck = J('b_neck', shed);
  bNeck.animate(80, t => {
    const ph = t * tau;
    return trs([Math.sin(ph) * .028, Math.cos(ph) * .010, Math.sin(ph * 2) * .016], 1, Math.sin(ph) * 3.4, [0, 1, 0]);
  });
  const bNeckPts = [
    [0, 0, 0, .26, .28], [.02, .06, .34, .24, .26], [.04, -.02, .72, .21, .23],
    [.04, -.16, 1.06, .20, .22], [.04, -.18, 1.24, .18, .20],
  ];
  sweep(bNeck, bNeckPts, babyCol(bNeckPts, true), .064, [1, 0, 0]);
  sweep(bNeck, bNeckPts.map((p, i) => [p[0], p[1] + p[3] * .92, p[2], .075 + .035 * Math.sin(i * 1.4), .030]), flameCol(false), .050, [1, 0, 0]);

  const addBabyTail = (name, off, s, phOff, topZ) => {
    const j = J(name, bCoil, off);
    j.animate(80, t => {
      const ph = t * tau + phOff;
      return trs([0, 0, Math.sin(ph) * .018], 1, s * Math.sin(ph) * 8.5, norm(.35, .45, .82));
    });
    const pts = [
      [0, 0, 0, .20, .19], [s * .29, -.05, .09, .17, .16],
      [s * .52, -.10, topZ * .46, .13, .12], [s * .60, -.12, topZ * .80, .085, .080],
      [s * .52, -.10, topZ, .044, .042],
    ];
    sweep(j, pts, babyCol(pts, false), .060, [0, 1, 0]);
    const tip = [s * .52, -.10, topZ];
    const plumes = [
      [tip, [tip[0] + s * .06, tip[1] - .02, tip[2] + .18, .082, .052], [tip[0] + s * .10, tip[1] - .03, tip[2] + .40, .022, .018]],
      [tip, [tip[0] - s * .05, tip[1] + .03, tip[2] + .16, .062, .040], [tip[0] - s * .02, tip[1] + .04, tip[2] + .34, .018, .015]],
      [tip, [tip[0] + s * .12, tip[1] + .02, tip[2] + .10, .055, .036], [tip[0] + s * .20, tip[1] + .03, tip[2] + .25, .016, .014]],
    ];
    for (const pl of plumes) {
      sweep(j, [[pl[0][0], pl[0][1], pl[0][2], .055, .048], pl[1], pl[2]], flameCol(false), .044, [0, 1, 0]);
    }
    j.dot([tip[0] + s * .14, tip[1] - .06, tip[2] + .44], [0, -1, 0], .024, 'ffda5e');
  };
  addBabyTail('b_tail_l', [-.88, -.08, .26], -1, 0, .74);
  addBabyTail('b_tail_r', [.86, .14, .28], 1, 2.3, .84);

  // ==================== ADULT FEIYI ====================
  const aHead = J('a_head', head);
  aHead.drive(pet.id, phases.map(({t,mask})=>[t, trs([0,0,0],mask)]));
  loft(aHead, [
    [-.34, .21, .21, .06], [-.20, .33, .34, .02], [-.04, .44, .42, -.03],
    [.10, .43, .41, -.06], [.24, .34, .36, -.06], [.36, .22, .25, -.01], [.45, .07, .08, .05],
  ], ([x, y, z], t) => {
    if (z > .26 && Math.abs(x) < .14) return tint('f5c249', 1.04);
    const sc = Math.sin(z * 30 + x * 18) * Math.sin(z * 30 - x * 18);
    if (sc < -.45) return tint('23151c', .95);
    return tint(sc > .48 ? 'f5c249' : 'de2a1b', .90 + .16 * t);
  }, .050);
  // Sculpted aristocratic dragon-serpent snout & golden nasal bridge
  sweep(aHead, [
    [0, -.14, .04, .27, .19], [0, -.42, 0, .24, .16], [0, -.72, -.04, .20, .14],
    [0, -.92, -.08, .15, .11], [0, -.99, -.11, .08, .06],
  ], ([x, y, z], t) => {
    if (z < -.12) return tint('1f151b', .96);
    if (Math.abs(x) < .07 && z > .02) return tint('f5c249', 1.04);
    return tint(t > .75 ? 'c4291b' : 'de2a1b', .95 + .10 * (1 - t));
  }, .045, [0, 0, 1]);
  sweep(aHead, [
    [0, -.22, .17, .082, .050], [0, -.54, .12, .062, .044],
    [0, -.86, .05, .046, .035], [0, -.96, -.02, .030, .024],
  ], 'f5c249', .042, [0, 0, 1]);
  // Gold brow crown tiara framing the shared turquoise forehead gem
  sweep(aHead, [
    [-.22, -.34, .22, .036, .026], [-.11, -.40, .33, .044, .030], [0, -.41, .38, .052, .034],
    [.11, -.40, .33, .044, .030], [.22, -.34, .22, .036, .026],
  ], 'f2c24e', .042, [0, 1, 0]);

  for (const s of [-1, 1]) {
    const lr = s < 0 ? 'l' : 'r';
    // Staring golden eyes with razor-sharp vertical split pupils + brow gems + fangs + nostrils
    bead(aHead, [s * .27, -.39, .08], .105, 'ffbe2e', .92);
    const en = norm(s * .44, -.89, .06);
    aHead.dot([s * .318, -.488, .086], en, .028, '120a0f');
    aHead.dot([s * .312, -.478, .128], norm(s * .40, -.84, .36), .020, '120a0f');
    aHead.dot([s * .312, -.478, .036], norm(s * .40, -.84, -.36), .020, '120a0f');
    aHead.dot([s * .285, -.491, .116], norm(s * .20, -.94, .28), .018, 'fffbe6');
    bead(aHead, [s * .14, -.40, .28], .036, '5ef2d8', .75);
    aHead.dot([s * .12, -.89, -.01], norm(s * .60, -.75, .25), .028, '1d0c10');
    // Curved ivory fangs
    sweep(aHead, [[s * .11, -.70, -.15, .024, .022], [s * .11, -.71, -.22, .016, .016], [s * .10, -.69, -.27, .009, .009]], 'fff4de', .038, [0, 1, 0]);
    // Fierce ink-and-gold brow ridges sweeping into dragon temple-ear fins
    sweep(aHead, [
      [s * .09, -.44, .16, .048, .034], [s * .28, -.35, .23, .062, .042],
      [s * .44, .02, .28, .068, .040], [s * .58, .36, .42, .045, .024], [s * .64, .46, .46, .018, .014],
    ], (p, t, cos) => tint(t > .74 ? '20141b' : cos > .3 ? 'f5c249' : '1f151b', 1.02), .040, [0, 1, 0]);
    // Carved vermilion cheek armor plates
    sweep(aHead, [
      [s * .24, -.48, -.06, .062, .036], [s * .39, -.20, -.08, .086, .042],
      [s * .48, .14, -.06, .072, .034], [s * .52, .32, -.02, .026, .018],
    ], (p, t, cos) => tint(cos < -.35 ? '20141b' : t > .65 ? 'f5c249' : 'de2a1b', 1.0), .044, [0, 1, 0]);

    // Bright vermilion & gold branching horns (max Z = 3.72 + .30 + .98 = 5.00 <= 5.1)
    const horn = J(`a_horn_${lr}`, aHead, [s * .19, .02, .30]);
    horn.drive(pet.id, [
      [0, trs([0, 0, 0], .20)], [.46, trs([0, 0, 0], .25)],
      [.62, trs([0, 0, 0], .78)], [.85, trs([0, 0, 0], 1.05)], [1, trs([0, 0, 0], 1)],
    ]);
    sweep(horn, [
      [0, 0, 0, .092, .084], [s * .18, .12, .30, .076, .070], [s * .44, .24, .58, .058, .054],
      [s * .66, .32, .80, .040, .038], [s * .62, .30, .98, .020, .020],
    ], hornCol(), .045, [0, 1, 0]);
    sweep(horn, [
      [s * .20, .13, .32, .056, .052], [s * .34, .02, .56, .038, .036], [s * .38, -.06, .74, .018, .018],
    ], hornCol(), .044, [0, 1, 0]);
    sweep(horn, [
      [s * .46, .25, .60, .050, .046], [s * .72, .28, .78, .034, .032], [s * .90, .30, .92, .018, .018],
    ], hornCol(), .044, [0, 1, 0]);

    // Flowing dragon mustache whiskers
    const wh = J(`a_whisker_${lr}`, aHead, [s * .22, -.76, -.08]);
    wh.animate(80, t => trs([0, 0, 0], 1, s * Math.sin(t * tau + (s > 0 ? .5 : 0)) * 7.5, norm(.2, .35, .91)));
    sweep(wh, [
      [0, 0, 0, .036, .032], [s * .34, -.08, -.06, .032, .028], [s * .74, .06, -.20, .026, .024],
      [s * 1.06, .26, -.08, .020, .018], [s * 1.18, .38, .08, .013, .013],
    ], (p, t) => tint(t < .45 ? 'f5c249' : t < .82 ? 'ef4622' : 'ffd65c', 1.04), .042, [0, 1, 0]);

    // Carved stepped side flame manes
    const mane = J(`a_mane_${lr}`, aHead, [s * .40, .08, .02]);
    mane.animate(80, t => trs([0, 0, 0], 1, s * Math.sin(t * tau - .6 + (s > 0 ? .3 : 0)) * 6.5, [0, 0, 1]));
    const locks = [
      [[0, 0, .18, .082, .046], [s * .34, .22, .26, .115, .048], [s * .68, .44, .34, .078, .034], [s * .84, .56, .30, .024, .018]],
      [[0, 0, .06, .092, .050], [s * .40, .24, .06, .128, .050], [s * .78, .48, .02, .084, .034], [s * .96, .62, -.06, .024, .018]],
      [[0, 0, -.08, .086, .046], [s * .36, .22, -.16, .116, .046], [s * .68, .42, -.28, .074, .032], [s * .82, .54, -.40, .022, .018]],
      [[0, 0, -.20, .074, .042], [s * .28, .18, -.34, .095, .040], [s * .52, .34, -.52, .060, .028], [s * .60, .42, -.66, .020, .016]],
    ];
    for (const l of locks) sweep(mane, l, flameCol(true), .048, [0, 1, 0]);
  }

  // Imperial crown & nape flame mane crest
  const maneTop = J('a_mane_crest', aHead, [0, .22, .26]);
  maneTop.animate(80, t => trs([0, 0, 0], 1, Math.sin(t * tau - .8) * 5.2, [1, 0, 0]));
  const crestLocks = [
    [[0, 0, .04, .10, .06], [0, .26, .48, .13, .055], [0, .52, .84, .075, .035], [0, .66, .98, .024, .018]],
    [[-.14, .02, .02, .085, .05], [-.26, .30, .40, .11, .048], [-.38, .58, .66, .068, .032], [-.46, .74, .78, .022, .016]],
    [[.14, .02, .02, .085, .05], [.26, .30, .40, .11, .048], [.38, .58, .66, .068, .032], [.46, .74, .78, .022, .016]],
    [[-.10, .08, -.10, .085, .05], [-.22, .42, .06, .11, .045], [-.32, .72, .08, .068, .030], [-.36, .88, .02, .022, .016]],
    [[.10, .08, -.10, .085, .05], [.22, .42, .06, .11, .045], [.32, .72, .08, .068, .030], [.36, .88, .02, .022, .016]],
  ];
  for (const cl of crestLocks) sweep(maneTop, cl, flameCol(true), .048, [1, 0, 0]);

  // Adult articulated jaw, chin flame beard & darting forked tongue
  const aJaw = J('a_jaw', aHead, [0, -.12, -.18]);
  aJaw.animate(80, t => trs([0, 0, 0], 1, -4.5 + Math.sin(t * tau * 2) * 3.8, [1, 0, 0]));
  sweep(aJaw, [
    [0, 0, 0, .22, .10], [0, -.34, -.03, .18, .085], [0, -.64, -.04, .13, .068], [0, -.76, -.02, .07, .045],
  ], ([x, y, z], t) => tint(z < -.05 ? 'f4dfbc' : 'c4291b', .96), .046, [0, 0, 1]);
  for (const s of [-1, 1]) {
    sweep(aJaw, [
      [s * .06, -.44, -.08, .052, .032], [s * .14, -.28, -.28, .068, .034],
      [s * .22, -.10, -.48, .045, .024], [s * .24, -.02, -.60, .018, .014],
    ], flameCol(true), .046, [0, 1, 0]);
  }
  const aTongue = J('a_tongue', aJaw, [0, -.44, .03]);
  aTongue.animate(80, t => {
    const ext = pulse(t, .42, .10) + pulse(t, .86, .08);
    return trs([0, .20 - .48 * ext, -.04 * ext], [.75, .14 + .86 * ext, .75], Math.sin(t * tau * 12) * ext * 15, [1, 0, 0]);
  });
  sweep(aTongue, [[0, .06, 0, .032, .018], [0, -.20, -.02, .028, .016], [0, -.42, -.05, .022, .013]], 'f23d52', .040, [0, 0, 1]);
  for (const s of [-1, 1]) {
    sweep(aTongue, [[0, -.40, -.05, .018, .012], [s * .08, -.54, -.06, .014, .011], [s * .14, -.64, -.04, .010, .009]], 'd92638', .040, [0, 0, 1]);
  }

  // Adult stage, soaring imperial neck & celadon-jade chest split medallion
  const aStage = J('a_stage', root);
  bead(aStage, [0, -.18, 1.66], .022, 'b82018');
  aStage.drive(pet.id, phases.map(({t,y,z,body})=>[
    t, trs([0,y+1.12*body,z-3.72*body],body),
  ]));

  const aNeck = J('a_neck', aStage, [0, -.18, 1.60]);
  aNeck.animate(80, t => {
    const ph = t * tau;
    return trs([Math.sin(ph) * .032, Math.cos(ph) * .014, Math.sin(ph * 2) * .018], 1, Math.sin(ph) * 2.4, [0, 1, 0]);
  });
  const aNeckPts = [
    [0, .04, -.16, .37, .43], [0, -.14, .34, .33, .36], [0, .14, .98, .28, .29],
    [0, -.26, 1.56, .25, .26], [0, -.82, 1.94, .23, .24], [0, -.94, 2.06, .19, .20],
  ];
  sweep(aNeck, aNeckPts, adultCol(aNeckPts, true), .088, [1, 0, 0]);
  sweep(aNeck, aNeckPts.slice(1).map((p, i) => [p[0], p[1] + p[3] * .98, p[2] + .04, .18 + .07 * Math.sin(i * 1.5), .036]), flameCol(true), .064, [1, 0, 0]);
  // Celestial celadon-jade pectoral medallion & gold lotus collar
  bead(aNeck, [0, -.44, .12], .11, '4fd1bc', .75);
  aNeck.box([0, -.44, .12], [.13, .06, .18], '5ef2d8', .045, .55, 45);
  sweep(aNeck, [
    [-.34, -.26, .22, .055, .042], [-.18, -.42, .02, .068, .046], [0, -.46, -.04, .074, .048],
    [.18, -.42, .02, .068, .046], [.34, -.26, .22, .055, .042],
  ], 'f2c24e', .052, [0, 1, 0]);

  // Twin separately writhing oriental serpent bodies + articulated flaming whip tails
  const addTwinBody = (lr, s, bodyPts, tailOff, tailPts, crestIdx, phBody, phTail) => {
    const evo = J(`a_body_${lr}_evo`, aStage, [s * .18, -.14, 1.56]);
    evo.drive(pet.id, [
      [0, trs([0, 0, 0], .24, s * -34)], [.40, trs([0, 0, 0], .30, s * -28)],
      [.55, trs([0, 0, 0], .72, s * -10)], [.85, trs([0, 0, 0], 1.03, s * 6)], [1, trs([0, 0, 0], 1, 0)],
    ]);
    sweep(evo, [[-s * .16, .04, .06, .34, .34], [0, 0, 0, .35, .34], [s * .22, -.16, -.22, .34, .32]], adultCol([[0, 0, 0, .35, .34], [s * .22, -.16, -.22, .34, .32]], false), .078, [0, 0, 1]);

    const body = J(`a_body_${lr}`, evo);
    body.animate(80, t => {
      const ph = t * tau + phBody;
      return trs([Math.sin(ph) * .035, Math.cos(ph) * .022, Math.sin(ph * 2) * .018], 1, Math.sin(ph) * 4.6, norm(s * .18, .22, .96));
    });
    sweep(body, bodyPts, adultCol(bodyPts, false), .090, [0, 0, 1]);
    sweep(body, bodyPts.map((p, i) => [p[0], p[1], p[2] + p[4] * .86, .034, .14 + .07 * Math.sin(i * 1.7 + phBody)]), flameCol(true), .066, [0, 0, 1]);
    // Celestial silk-fire crest ribbon streaming off each body's high arch
    const cp = bodyPts[crestIdx];
    sweep(body, [
      [cp[0], cp[1], cp[2] + .18, .07, .034], [cp[0] + s * .36, cp[1] + .16, cp[2] + .58, .13, .036],
      [cp[0] + s * .62, cp[1] + .28, cp[2] + .92, .085, .028], [cp[0] + s * .48, cp[1] + .34, cp[2] + 1.18, .024, .016],
    ], flameCol(true), .062, [0, 1, 0]);

    const tail = J(`a_tail_${lr}`, body, tailOff);
    tail.animate(80, t => {
      const ph = t * tau + phTail;
      return trs([0, 0, Math.sin(ph) * .025], 1, Math.sin(ph) * 9.5, norm(s * .25, .42, .87));
    });
    sweep(tail, tailPts, adultCol(tailPts, false), .064, [0, 1, 0]);
    const tip = tailPts[tailPts.length - 1];
    const tailFlames = [
      [tip, [tip[0] + s * .22, tip[1] - .06, tip[2] + .34, .125, .042], [tip[0] + s * .36, tip[1] - .08, tip[2] + .70, .068, .028], [tip[0] + s * .24, tip[1] - .04, tip[2] + .94, .020, .016]],
      [tip, [tip[0] - s * .14, tip[1] + .08, tip[2] + .30, .105, .036], [tip[0] - s * .22, tip[1] + .12, tip[2] + .62, .054, .024], [tip[0] - s * .10, tip[1] + .12, tip[2] + .82, .018, .015]],
      [tip, [tip[0] + s * .34, tip[1] + .04, tip[2] + .16, .095, .034], [tip[0] + s * .54, tip[1] + .06, tip[2] + .38, .048, .022], [tip[0] + s * .62, tip[1] + .08, tip[2] + .54, .018, .014]],
      [tip, [tip[0] + s * .06, tip[1] - .12, tip[2] + .24, .082, .032], [tip[0] + s * .14, tip[1] - .16, tip[2] + .50, .042, .020], [tip[0] + s * .08, tip[1] - .14, tip[2] + .68, .016, .014]],
    ];
    for (const tf of tailFlames) {
      sweep(tail, [[tf[0][0], tf[0][1], tf[0][2], .064, .048], tf[1], tf[2], tf[3]], flameCol(true), .052, [0, 1, 0]);
    }
    tail.dot([tip[0] + s * .30, tip[1] - .12, tip[2] + .84], [0, -1, 0], .032, 'ffd65c');
    tail.dot([tip[0] - s * .16, tip[1] - .06, tip[2] + .68], [0, -1, 0], .026, '5ae8d0');
  };

  addTwinBody('l', -1, [
    [0, 0, 0, .35, .34], [-.55, -.45, -.62, .34, .32], [-1.12, -.74, -1.25, .33, .29],
    [-2.02, -.34, -1.28, .31, .27], [-2.56, .38, -.78, .28, .25], [-2.16, 1.00, -1.32, .25, .22],
    [-1.65, 1.16, -1.32, .22, .20],
  ], [-1.65, 1.16, -1.32], [
    [0, 0, 0, .21, .20], [-.62, -.05, .08, .17, .16], [-1.18, -.20, .48, .13, .12],
    [-1.36, -.30, 1.08, .085, .080], [-1.08, -.24, 1.56, .042, .040],
  ], 4, 0, 1.7);

  addTwinBody('r', 1, [
    [0, 0, 0, .35, .34], [.62, -.12, -.58, .34, .32], [1.26, -.56, -1.26, .33, .29],
    [1.96, -.72, -.74, .30, .27], [2.48, -.02, -1.30, .27, .24], [2.26, .76, -1.32, .23, .21],
  ], [2.26, .76, -1.32], [
    [0, 0, 0, .22, .21], [.52, .04, .22, .17, .16], [.80, -.10, .82, .125, .120],
    [.68, -.20, 1.48, .080, .075], [.36, -.16, 1.92, .040, .040],
  ], 3, 3.4, 5.1);

  // Spread fiery membrane wings (articulated shoulder -> inner arm -> outer pinions)
  for (const s of [-1, 1]) {
    const lr = s < 0 ? 'l' : 'r';
    const wEvo = J(`a_wing_${lr}_evo`, aStage, [s * .26, .22, 2.18]);
    wEvo.drive(pet.id, [
      [0, trs([0, 0, 0], .18, s * 60)], [.42, trs([0, 0, 0], .24, s * 54)],
      [.56, trs([0, 0, 0], .76, s * 20)], [.85, trs([0, 0, 0], 1.04, s * -7)], [1, trs([0, 0, 0], 1, 0)],
    ]);
    sweep(wEvo, [
      [-s * .10, -.04, -.04, .16, .12], [s * .18, .08, .22, .17, .10], [s * .44, .18, .48, .10, .06],
    ], flameCol(true), .068, [0, 1, 0]);

    const wIn = J(`a_wing_${lr}_in`, wEvo);
    wIn.animate(80, t => {
      const flap = Math.sin(t * tau + (s > 0 ? .18 : 0)) * 5.2;
      return trs([0, 0, 0], 1, -s * flap, norm(0, .94, .34));
    });
    const arm = [
      [0, 0, 0, .135, .115], [s * .50, .20, .54, .118, .098],
      [s * 1.04, .34, 1.32, .100, .086], [s * 1.46, .40, 2.02, .088, .080],
    ];
    sweep(wIn, arm, (p, t, cos) => tint(cos > .25 ? 'e8b649' : '20141b', 1.02), .068, [0, 1, 0]);
    const innerLow = [
      [s * .06, .04, -.46, .04, .03], [s * .56, .24, -.12, .04, .03],
      [s * 1.10, .38, .34, .04, .03], [s * 1.54, .44, .72, .04, .03],
    ];
    webBetween(wIn, arm, innerLow, .092, .08);
    // Stepped golden shoulder covert fire feathers arching along inner wing arm
    for (let k = 0; k < 3; k++) {
      const f = .22 + k * .26, bx = s * (1.46 * f), by = .40 * f, bz = 2.02 * f;
      sweep(wIn, [
        [bx, by, bz + .04, .08, .036], [bx + s * .34, by + .12, bz + .32, .12, .036],
        [bx + s * .62, by + .22, bz + .42, .072, .026], [bx + s * .76, by + .28, bz + .36, .020, .016],
      ], flameCol(true), .064, [0, 1, 0]);
    }

    const wOut = J(`a_wing_${lr}_out`, wIn, [s * 1.46, .40, 2.02]);
    wOut.animate(80, t => {
      const lag = Math.sin(t * tau - .85 + (s > 0 ? .18 : 0)) * 6.4;
      return trs([0, 0, 0], 1, -s * lag, norm(0, .86, .51));
    });
    // Wrist alula horn-claw
    sweep(wOut, [[0, 0, 0, .062, .052], [s * .14, -.08, .20, .042, .036], [s * .20, -.16, .38, .016, .016]], hornCol(), .048, [0, 1, 0]);
    const f1 = [[0, 0, 0, .068, .058], [s * .66, -.04, .44, .054, .046], [s * 1.32, -.14, .46, .040, .034], [s * 1.60, -.24, .12, .022, .020]];
    const f2 = [[0, 0, 0, .060, .050], [s * .64, .02, .06, .046, .038], [s * 1.24, -.06, -.18, .034, .028], [s * 1.54, -.16, -.60, .020, .018]];
    const f3 = [[0, 0, 0, .054, .044], [s * .52, .06, -.34, .042, .034], [s * 1.00, .02, -.84, .030, .024], [s * 1.20, -.04, -1.36, .018, .016]];
    const f4 = [[0, 0, 0, .048, .040], [s * .30, .08, -.64, .036, .030], [s * .58, .08, -1.30, .026, .022], [s * .68, .06, -1.86, .016, .014]];
    const sparCol = (p, t, cos) => tint(cos > .2 ? 'e8b649' : '1f151b', 1.02);
    for (const fg of [f1, f2, f3, f4]) sweep(wOut, fg, sparCol, .058, [0, 1, 0]);
    webBetween(wOut, f1, f2, .090, .07);
    webBetween(wOut, f2, f3, .090, .07);
    webBetween(wOut, f3, f4, .090, .06);
    // Trailing blazing flame wisps & celadon-jade spark accents off outer wingtips
    for (const tip of [f1[3], f2[3], f3[3]]) {
      sweep(wOut, [
        [tip[0], tip[1], tip[2], .056, .026],
        [tip[0] + s * .14, tip[1] - .04, tip[2] - .16, .072, .024],
        [tip[0] + s * .06, tip[1] - .02, tip[2] - .42, .020, .014],
      ], flameCol(true), .062, [0, 1, 0]);
    }
    wOut.dot([s * .96, -.10, .14], norm(s * .2, -.96, .15), .046, '5ae8d0');
    wOut.dot([s * .84, -.04, -.44], norm(s * .2, -.96, .15), .036, 'ffd65c');
  }
}
