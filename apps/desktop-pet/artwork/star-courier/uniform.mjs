import { joint, loft, cord, line, grid, paint, side, sides, smooth } from './geometry.mjs';

export function uniform() {
  joint('root', null, [0, 0, 0]);
  joint('hips', 'root', [0, 505, 0]);
  joint('chest', 'hips', [0, 521, 0]);
  const spine = ([y]) => {
    const a = smooth(y, 495, 602);
    return { hips: 1 - a, chest: a };
  };
  loft(
    'turn',
    'hips',
    [
      [547, 66, 54],
      [523, 86, 62],
      [497, 102, 68],
      [472, 107, 73],
      [450, 88, 60],
      [441, 34, 41],
      [439, 0, 0],
    ],
    (x, f, [y]) => (f > 0 ? [438 + x * 51, 1010 - y] : [1098 - x * 76, Math.max(565, 1010 - y)])
  );
  const coat = [
    [707, 36, 36],
    [698, 73, 53],
    [684, 89, 66],
    [663, 101, 69],
    [643, 100, 71],
    [617, 94, 74],
    [585, 98, 72],
    [550, 106, 75],
    [524, 113, 78],
    [498, 122, 81],
    [486, 119, 78],
    [480, 118, 78],
    [463, 124, 81],
    [456, 126, 82],
    [451, 117, 72],
    [450, 0, 0],
  ];
  loft(
    'turn',
    spine,
    coat,
    (x, f, [y, w]) =>
      f > 0
        ? [438 + x * (y > 550 ? w * 0.76 : Math.min(w - 5, 115)), Math.min(550, 1010 - y)]
        : [1097 - x * (y > 560 ? w * 0.79 : Math.min(109, w * 0.88)), Math.min(548, 1010 - y)],
    { round: 0.85, detail: (x, f) => (f > 0 ? (Math.abs(x) < 0.22 ? -6 : 3) : 0) }
  );
  loft(
    'turn',
    'chest',
    [
      [776, 13, 12],
      [760, 35, 34],
      [722, 34, 33],
      [693, 36, 35],
    ],
    paint(421, 263)
  );
  // A distinct scarf rim surrounds the raised pilot lenses and nape.
  loft(
    'turn',
    'chest',
    [
      [737, 33, 32],
      [735, 57, 51],
      [725, 74, 69],
      [714, 71, 74],
      [704, 83, 82],
      [689, 84, 87],
      [680, 76, 74],
      [671, 48, 57],
      [670, 2, 1],
    ],
    (x, f, [y, w]) =>
      f > 0
        ? [439 + x * (w - 10), Math.min(324, Math.max(281, 1010 - y))]
        : [1096 - x * (w - 14), Math.min(325, Math.max(290, 1010 - y))],
    { depth: 1 }
  );
  for (const s of sides) {
    cord(
      'turn',
      [
        [27 * s, 690, 73, 20],
        [27 * s, 690, 83, 23],
        [27 * s, 690, 86, 22],
        [27 * s, 690, 89, 17],
        [27 * s, 690, 91, 0.1],
      ],
      'chest',
      (a, b, i) => [440 + s * 27 + a * [21, 23, 22, 17, 0][i], 321 - b * [21, 23, 22, 17, 0][i]],
      [1, 0, 0],
      28
    );
    leg(s);
    arm(s);
  }
  bag();
  lantern();
}
function leg(s) {
  const id = side(s),
    upper = 'thigh.' + id,
    shin = 'calf.' + id,
    foot = 'boot.' + id,
    x = 64 * s;
  joint(upper, 'hips', [x, 505, 0]);
  joint(shin, upper, [x, 291, 0]);
  joint(foot, shin, [x, 75, 0]);
  const cloth = [
    [543, 16, 25],
    [526, 46, 46],
    [504, 57, 61],
    [480, 61, 68],
    [449, 62, 72],
    [399, 68, 73],
    [350, 74, 79],
    [326, 76, 83],
    [320, 80, 85],
    [300, 79, 84],
    [286, 83, 86],
    [272, 85, 87],
    [266, 80, 84],
    [264, 47, 49],
    [263, 24, 26],
    [263, 0, 0],
  ];
  loft(
    'turn',
    upper,
    cloth,
    (h, f, [y, w]) => {
      const a = Math.max(0, (y - 260) / 230),
        cx = 88 - 36 * a;
      const tx = 438 + s * cx + h * Math.min(cx - 10, w - 9);
      return [
        f === 1 ? tx : 1097 - (tx - 438),
        Math.min(727 - h * s * 10, Math.max(494, 1010 - y - h * s * 11)),
      ];
    },
    { x, round: 0.88, detail: (h) => Math.cos(h * 12) * 2 }
  );
  loft(
    'turn',
    shin,
    [
      [305, 8, 9],
      [300, 21, 22],
      [294, 27, 26],
      [271, 27, 28],
      [241, 27, 30],
      [208, 25, 28],
      [151, 21, 22],
      [93, 18, 20],
    ],
    (h, f, [y]) => [f === 1 ? 519 + h * 18 : 1021 - h * 18, Math.min(832, Math.max(759, 1010 - y))],
    { x }
  );
  // Toe and heel have independent depth sections and UV charts. The
  // outer leather panel is from the side view of the original boot.
  const boot = [
    [172, 22, 25, 0],
    [169, 35, 35, 0],
    [162, 40, 40, 0],
    [145, 40, 41, 0],
    [140, 35, 34, 0],
    [125, 35, 37, 0],
    [111, 37, 42, 1],
    [93, 35, 40, 2],
    [76, 33, 45, 4],
    [65, 36, 54, 11],
    [56, 39, 66, 21],
    [50, 43, 75, 28],
    [40, 45, 78, 31],
    [31, 46, 80, 32],
    [25, 46, 80, 32],
    [24, 48, 82, 32],
    [8, 48, 82, 32],
    [1, 45, 80, 32],
    [0, 0, 0, 32],
  ];
  const ring = boot.map(([y, w, d, z]) => [y, w, d, x, z]);
  for (const dir of [0, 1, 2, 3])
    grid(
      dir % 2 ? 'courier' : 'turn',
      12,
      ring.length - 1,
      (u, v, c, i) => {
        const [y, w, d, , z] = ring[i],
          a = ((dir + u - 0.5) * Math.PI) / 2;
        const curve = (k) => Math.sign(k) * Math.abs(k) ** 0.78;
        const nx = curve(Math.sin(a)),
          nz = curve(Math.cos(a));
        const uv =
          dir === 0
            ? [528 + nx * (w - 5), Math.min(1006, Math.max(842, 1010 - y))]
            : dir === 2
              ? [1004 - nx * (w - 6), Math.max(844, 1008 - y)]
              : [
                  y > 79 ? 406 + nz * 24 : 410 + (z + nz * d) * 0.69,
                  Math.min(958, Math.max(839, 959 - y * 0.73)),
                ];
        return [[x + nx * w, y, z + nz * d], uv, foot];
      },
      true
    );
  loft(
    '#522e2b',
    foot,
    [
      [5, 46, 82, x, 32],
      [1, 46, 82, x, 32],
      [-1, 42, 78, x, 32],
      [-1, 0, 0, x, 32],
    ],
    paint(0, 0),
    { round: 0.63 }
  );
  for (const z of [-26, -8, 16, 39, 60, 80, 96]) {
    const w = z > 82 ? 25 : 33;
    line(
      '#915338',
      foot,
      [
        [x - w, -1, z + 6],
        [x, -1, z],
        [x + w, -1, z + 6],
      ],
      2
    );
  }
  for (const k of sides)
    line(
      '#edb572',
      foot,
      [
        [x, 126, 41],
        [x + k * 27, 134, 44],
        [x + k * 40, 120, 45],
        [x + k * 30, 113, 46],
        [x, 124, 44],
        [x + k * 20, 91, 47, 1],
      ],
      3.4
    );
}
function arm(s) {
  const id = side(s),
    arm = 'arm.' + id,
    fore = 'forearm.' + id,
    hand = 'hand.' + id,
    x = s * 110;
  joint(arm, 'chest', [x, 644, 0]);
  joint(fore, arm, [x, 506, 0]);
  joint(hand, fore, [x, 389, 0]);
  // The neutral arm runs down the Y axis. Sections run across the A-pose
  // sleeve at its actual angle in the turnaround, preserving the sailboat badge.
  const map = (h, f, [y, w, , cx, z, u, v, r]) => {
    const delta = s * h * (r ?? w) * (y > 545 ? 0.5 : 0.58);
    return [u + delta * (y > 472 ? 0.65 : 1) - (y > 455 ? 9 : 1), v - delta * (y > 472 ? 0.45 : 0.72)];
  };
  const sections = (a) => a.map(([y, w, d, u, v, r]) => [y, w, d, x, 0, u, v, r]);
  loft(
    'turn',
    arm,
    sections([
      [677, 9, 9, 522, 344, 8],
      [667, 31, 30, 528, 349, 22],
      [646, 45, 45, 538, 361, 33],
      [616, 48, 46, 550, 379, 39],
      [570, 44, 48, 567, 406, 42],
      [546, 51, 51, 578, 419, 43],
      [524, 47, 48, 582, 425, 40],
      [502, 46, 43, 583, 432, 36],
      [479, 33, 32, 586, 436, 28],
      [472, 3, 3, 587, 437, 3],
    ]),
    map
  );
  // Enamel sail pin from the original standing sleeve.
  grid(
    'courier',
    10,
    8,
    (u, v) => {
      const a = (0.21 + 0.29 * u) * Math.PI;
      return [[x + s * Math.sin(a) * 49, 634 - 44 * v, Math.cos(a) * 49], [298 + u * 32, 335 + v * 35], arm];
    },
    s === 1
  );
  loft(
    'turn',
    fore,
    sections([
      [546, 8, 8, 566, 414, 6],
      [531, 41, 39, 572, 421, 34],
      [516, 49, 48, 576, 432, 39],
      [490, 57, 58, 582, 448, 48],
      [465, 61, 58, 591, 464, 53],
      [437, 59, 59, 601, 478, 54],
      [431, 55, 56, 602, 480, 50],
      [428, 40, 41, 608, 487, 36],
      [423, 39, 40, 615, 494, 36],
      [402, 38, 38, 627, 508, 35],
      [391, 34, 33, 633, 515, 31],
      [388, 21, 23, 635, 518, 18],
    ]),
    map
  );
  loft(
    'turn',
    hand,
    sections([
      [408, 13, 12, 630, 515, 13],
      [386, 21, 22, 646, 528, 20],
      [365, 28, 27, 661, 542, 25],
      [345, 29, 25, 672, 553, 25],
      [331, 24, 21, 678, 559, 18],
      [325, 12, 13, 681, 562, 10],
      [323, 1, 1, 683, 562, 1],
    ]),
    map
  );
}
function bag() {
  joint('satchel', 'hips', [-119, 498, 40]);
  // Both ends of the strap terminate in the same buckle. Fade the lower
  // weights into the bag so its swing does not detach it from the coat.
  const strap = [
    [-128, 484, 57],
    [-89, 506, 75],
    [-49, 543, 84],
    [-13, 583, 77],
    [36, 633, 71],
    [70, 677, 42],
    [79, 689, -8],
    [74, 675, -49],
    [38, 644, -72],
    [-11, 598, -76],
    [-58, 553, -71],
    [-106, 510, -47],
    [-133, 491, 2],
    [-129, 485, 55],
  ];
  const bind = (i) => (i < 2 || i >= 12 ? 'satchel' : i < 3 || i >= 10 ? 'hips' : 'chest');
  cord(
    '#442125',
    strap.map((p) => [...p, 10, 5]),
    bind,
    undefined,
    [1, 1, 0]
  );
  cord(
    '#9a5532',
    strap.map(([x, y, z]) => [x, y, z + Math.sign(z) * 2, 8, 5]),
    bind,
    undefined,
    [1, 1, 0]
  );
  line(
    '#df9855',
    bind,
    strap.map(([x, y, z]) => [x - 5, y + 2, z + Math.sign(z) * 6]),
    1.3
  );
  const rows = [
    [499, 46, 18],
    [496, 58, 25],
    [485, 60, 28],
    [463, 61, 32],
    [449, 62, 33],
    [442, 62, 31],
    [410, 62, 31],
    [401, 59, 29],
    [398, 54, 25],
    [397, 0, 0],
  ];
  loft(
    'courier',
    'satchel',
    rows,
    (h, f, [y]) => {
      const t = (499 - y) / 102;
      return f > 0 ? [283 + h * 49 - t * 13, 511 + t * 89 + h * 7] : [312 + h * 7 - t * 12, 522 + t * 71];
    },
    {
      x: -129,
      depth: 57,
      round: 0.35,
      transform: ([x, y, z]) => [x - 25 - (z - 57) * 0.53, y - 6, z - 14 + (x + 129) * 0.45],
    }
  );
}
function lantern() {
  joint('lamp', 'hand.L', [110, 356, 5]);
  const rows = [
    [312, 2],
    [310, 12],
    [304, 18],
    [294, 18],
    [289, 32],
    [283, 33],
    [266, 49],
    [261, 51],
    [257, 43],
    [185, 43],
    [181, 47],
    [176, 46],
    [163, 25],
    [156, 21],
    [150, 17],
    [147, 9],
    [145, 1],
  ];
  const rings = rows.map(([y, r]) => [y, r, r, 110, 5]);
  loft('courier/0.8', 'lamp', rings, (h, f, [y, w]) => [588 + h * Math.max(1, w - 4), Math.min(652, 802 - y)], {
    segments: 6,
    round: 0.8,
  });
  const loop = [
    [82, 280, 5],
    [82, 306, 5],
    [86, 340, 5],
    [97, 355, 5],
    [110, 359, 5],
    [123, 355, 5],
    [134, 340, 5],
    [138, 306, 5],
    [138, 280, 5],
  ];
  line('#633525', 'lamp', loop, 4.7);
  line(
    '#ffbe52',
    'lamp',
    loop.map(([x, y, z]) => [x + 1, y, z + 2]),
    2.4
  );
  for (const s of sides)
    for (const k of sides)
      line(
        '#703c26',
        'lamp',
        [
          [110 + 32 * s, 261, 5 + 30 * k],
          [110 + 32 * s, 182, 5 + 30 * k],
        ],
        2.8
      );
}
