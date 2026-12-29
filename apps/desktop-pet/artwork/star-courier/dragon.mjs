import { joint, grid, cord, line, family, mix, side, sides, sample, smooth } from './geometry.mjs';

export function dragon() {
  tail();
  wings();
  streamers();
}
function tail() {
  const joints = Array.from({ length: 13 }, (_, i) => [0, 493, -47 - i * 48]);
  const bind = family('tail', 'hips', joints);
  const curve = [
    [0, 48, 220, 507, 0, -23],
    [1, 52, 190, 513, -5, -23],
    [2, 51, 162, 523, -12, -23],
    [3, 49, 140, 540, -20, -17],
    [4, 46, 124, 560, -26, -9],
    [5, 42, 113, 587, -24, -6],
    [6, 37, 111, 613, -25, 0],
    [7, 31, 115, 649, -23, 7],
    [8, 25, 126, 677, -15, 11],
    [9, 20, 145, 705, -9, 12],
    [10, 14, 170, 717, -5, 8],
    [11, 9, 201, 732, -2, 5],
    [12, 0.5, 240, 736, 0, 2],
  ];
  const shape = Array.from({ length: 49 }, (_, i) => sample(curve, i / 4));
  cord(
    'courier',
    shape.map(([t, r]) => [0, 493, -47 - t * 48, r]),
    (i) => bind(i / 4),
    (a, b, i) => {
      const [, , x, y, dx, dy] = shape[i];
      return [x - b * dx + a * dy * 0.28, y - b * dy - a * dx * 0.28];
    },
    [1, 0, 0],
    20
  );
  for (let i = 0; i < 11; i++) {
    const r = curve[i][1],
      z = -47 - i * 48;
    const path = [
      [0, 493 + r * 0.76, z + 12, 10, 31],
      [0, 493 + r * 1.12, z - 2, 9, 22],
      [0, 493 + r * 1.34, z - 15, 6, 15],
      [0, 493 + r * 1.53, z - 34, 4, 8],
      [0, 493 + r * 1.55, z - 47, 0.3, 0.3],
    ];
    cord('courier', path, 'tail' + i, (a, b, r, v) => [162 - v * 18 + b * 5, 476 - v * 10 + a * 2]);
  }
}
function streamers() {
  for (const s of sides) {
    const id = 'scarf.' + side(s);
    const count = s > 0 ? 10 : 8;
    const centers = Array.from({ length: count }, (_, i) => [s * (33 + i * 3), 698, -55 - i * 36]);
    const bind = family(id, 'chest', centers);
    const path = centers.map((p, i) => [...p, 25 + i * 0.75, 6]);
    const source = [
      [0, 462, 341, 12],
      [0.2, 506, 342, 11],
      [0.4, 551, 326, 12],
      [0.6, 592, 332, 16],
      [0.78, 624, 374, 16],
      [1, 673, 372, 23],
    ];
    cord(
      'courier',
      path,
      (r) => bind(r),
      (a, b, i, v) => {
        const [, x, y, w] = sample(source, v);
        return [x, y + a * w];
      },
      [0, 1, 0],
      10
    );
    const [x, y, z] = centers.at(-1);
    for (let i = -3; i <= 3; i++) {
      line(
        '#a81f29',
        id + (count - 1),
        [
          [x, y + i * 8, z],
          [x + i * 1.5, y + i * 9, z - 17],
          [x + 4, y + i * 8 - 5, z - 29 - (i % 2) * 6, 1],
        ],
        3.6
      );
    }
    line(
      '#ed9957',
      id + (count - 1),
      [
        [x + 6, y - 27, z + 5],
        [x + 7, y + 27, z + 5],
      ],
      2.1
    );
  }
}

// Traced membrane contours from the expanded wing. Each joint deforms
// both sides plus the raised leading edge. The three spars bow in depth.
const top = [
  [69, 795],
  [89, 766],
  [141, 733],
  [179, 659],
  [194, 613],
  [224, 620],
  [246, 656],
  [280, 680],
  [325, 684],
  [368, 675],
  [398, 682],
  [444, 642],
  [509, 615],
  [554, 618],
  [577, 621],
  [630, 610],
  [690, 580],
  [749, 570],
  [765, 606],
  [794, 611],
  [855, 578],
  [940, 552],
  [984, 553],
  [974, 586],
  [1005, 600],
  [1090, 594],
  [1160, 587],
  [1200, 602],
  [1181, 637],
  [1240, 662],
  [1317, 688],
  [1340, 712],
  [1375, 765],
  [1412, 807],
  [1447, 869],
  [1458, 916],
];
const bottom = [
  [69, 876],
  [82, 941],
  [98, 908],
  [138, 886],
  [199, 872],
  [256, 878],
  [300, 890],
  [342, 923],
  [353, 972],
  [383, 910],
  [430, 879],
  [480, 863],
  [527, 855],
  [584, 864],
  [633, 888],
  [672, 937],
  [680, 970],
  [692, 901],
  [722, 863],
  [771, 835],
  [826, 820],
  [878, 820],
  [925, 834],
  [966, 863],
  [986, 899],
  [1002, 814],
  [1046, 776],
  [1115, 748],
  [1171, 739],
  [1233, 745],
  [1298, 758],
  [1379, 796],
  [1429, 848],
  [1458, 918],
];
function wings() {
  for (const s of sides) {
    const root = 'wing.' + side(s),
      fan = 'fan.' + side(s),
      tip = 'tip.' + side(s);
    const verts = (x, y) => {
      const u = (x - 70) / 1390,
        v = (940 - y) / 356;
      return [
        s * (58 + 630 * u + 30 * v),
        637 + 195 * v - 28 * u,
        -51 - 225 * u - 55 * v - 34 * Math.sin(u * Math.PI),
      ];
    };
    joint(root, 'chest', verts(81, 927));
    joint(fan, root, verts(212, 653));
    joint(tip, fan, verts(823, 620));
    const weight = (x, y) => {
      const lift = smooth(x, 106, 385) * smooth(957 - y, 0, 171);
      const end = smooth(x, 687, 1050);
      return { [root]: (1 - lift) * (1 - end), [fan]: lift * (1 - end), [tip]: end };
    };
    const xs = [...new Set([...top, ...bottom].map((p) => p[0]))].sort((a, b) => a - b);
    const surface = (x, t, f) => {
      const y = mix(sample(top, x)[1], sample(bottom, x)[1], t),
        p = verts(x, y);
      p[2] += Math.sin(t * Math.PI) * 18 + f * (Math.sin(t * Math.PI) * 3 + 1);
      return [p, [x, y], weight(x, y)];
    };
    for (const f of sides) grid('flight', xs.length - 1, 12, (u, v, i) => surface(xs[i], v, f), f * s > 0);
    for (const t of [0, 1]) {
      const points = xs.map((x) => surface(x, t, 0));
      line(
        t ? '#8d4d28' : '#edab47',
        (i) => points[i][2],
        points.map(([p]) => p),
        1.5
      );
    }
    const claws = [
      [
        [180, 650],
        [193, 614],
        [227, 588],
        [258, 574],
        [291, 575],
        [311, 583],
      ],
      [
        [241, 695],
        [284, 736],
        [331, 829],
        [356, 914],
        [354, 978],
      ],
      [
        [397, 706],
        [515, 733],
        [586, 779],
        [666, 890],
        [680, 968],
      ],
      [
        [625, 652],
        [773, 675],
        [872, 730],
        [952, 826],
        [986, 902],
      ],
    ];
    for (const points of claws) {
      const path = points.map(([x, y], i) => [...verts(x, y), i === points.length - 1 ? 0.4 : 9 - i]);
      cord(
        'flight',
        path,
        (i) => weight(...points[i]),
        (a, b, i) => points[i]
      );
    }
  }
}
