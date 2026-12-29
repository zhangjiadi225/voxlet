import {
  joint,
  grid,
  cord,
  line,
  paint,
  sides,
  side,
  family,
  lerp,
  sample,
  clamp,
  mix,
  tau,
} from './geometry.mjs';

// y on the turnaround, half-width, front and rear depth, front UV half-width,
// rear UV half-width. The nose, cheeks, chin and nape have different profiles.
const sections = [
  [64, 3, 8, -12, 3, 3],
  [69, 40, 46, -52, 36, 37],
  [80, 68, 68, -75, 60, 60],
  [96, 87, 85, -96, 78, 78],
  [114, 102, 96, -107, 93, 94],
  [138, 113, 102, -116, 105, 106],
  [160, 117, 103, -120, 109, 110],
  [178, 115, 99, -120, 112, 111],
  [185, 112, 98, -119, 111, 110],
  [195, 109, 96, -117, 105, 104],
  [207, 106, 94, -114, 100, 103],
  [220, 102, 94, -110, 95, 100],
  [228, 97, 96, -104, 91, 97],
  [236, 92, 92, -96, 87, 94],
  [246, 83, 86, -85, 78, 85],
  [255, 73, 83, -72, 69, 72],
  [263, 60, 80, -57, 57, 55],
  [270, 45, 75, -32, 43, 39],
  [277, 28, 70, 4, 24, 22],
  [280, 7, 61, 43, 6, 6],
];
function face(x, y) {
  const [, w, front, back, uw] = sample(sections, y);
  const n = clamp(x / w, -1, 1);
  const nose = Math.exp(-((x / 9) ** 2) - ((y - 230) / 7) ** 2) * 3.8;
  const sockets = Math.exp(-(((Math.abs(x) - 41) / 20) ** 2) - ((y - 206) / 17) ** 2) * 3;
  const z =
    front - (front - back) * 0.5 * (1 - Math.sqrt(Math.max(0, 1 - n * n))) * (0.72 + 0.28 * Math.abs(n) ** 6);
  return [
    [x, 1010 - y, z + nose - sockets],
    [438 + n * uw, y],
  ];
}
export function portrait() {
  joint('head', 'chest', [0, 721, 1]);
  joint('lids', 'head', [0, 802, 0]);
  joint('smile', 'head', [0, 758, 86]);
  // The smile is a curved lip patch from D's running face. Rotate the
  // painted coordinates back to level, then open it about the upper lip.
  grid(
    'courier',
    16,
    10,
    (u, v) => {
      const dx = 2 * u - 1,
        k = Math.sqrt(1 - v * v);
      const [p] = face(dx * (17 * k + 1), 246 + v * 23 + dx * dx * 3 * v);
      p[2] += 2.75;
      return [p, [1262.8 + dx * 10.4 * k - v * 3.3, 330.1 + 15.1 * v + dx * 3.8 * k], 'smile'];
    },
    true
  );
  // A recessed closed-eye texture lives under the two curved eye patches.
  // The open eyes fold into it using one joint, preserving the face profile.
  const ys = [...new Set([...sections.map((a) => a[0]), 181, 224, 232, 242])].sort((a, b) => a - b);
  for (const region of [
    [-1, -0.68],
    [-0.68, 0.68],
    [0.68, 1],
  ])
    for (let j = 1; j < ys.length; j++) {
      const prev = ys[j - 1],
        y = ys[j];
      const shut = region[0] === -0.68 && prev >= 185 && y <= 224;
      grid(
        shut ? 'flight' : 'turn',
        region[0] === -0.68 ? 32 : 10,
        1,
        (u, v) => {
          const h = mix(prev, y, v),
            x = mix(...region, u) * sample(sections, h)[1];
          const [p, [a, b]] = face(x, h);
          const uv = shut ? [451 + (a - 438) * 1.78, 387 + (b - 209) * 1.24] : [a, b];
          return [p, uv, 'head'];
        },
        true
      );
    }
  grid('turn', 32, sections.length - 1, (u, v, c, i) => {
    const [y, w, front, back, , uw] = sections[i],
      a = (u - 0.5) * Math.PI;
    const x = Math.sin(a);
    return [
      [x * w, 1010 - y, mix(front, back, 0.5 + 0.5 * Math.cos(a))],
      [1097 - x * uw, Math.min(262, y)],
      'head',
    ];
  });
  for (const s of sides) {
    grid(
      'turn',
      18,
      12,
      (u, v) => {
        const [p, uv] = face(s * mix(9, 72, u), mix(183, 226, v));
        p[2] += 2.1;
        return [p, uv, 'lids'];
      },
      s > 0
    );
    // Forked antlers and gold fin ears. UVs on both surfaces, no billboard.
    const antler = [
      [50, 918, 8, 16],
      [62, 937, -1, 16],
      [72, 957, -8, 13],
      [72, 969, -13, 11],
      [65, 982, -18, 9],
      [53, 994, -22, 6],
      [49, 1002, -23, 1],
    ];
    const hornU = [
      [492, 88, 12],
      [499, 75, 13],
      [509, 59, 11],
      [509, 45, 9],
      [500, 33, 8],
      [488, 23, 5],
      [484, 11, 1],
    ];
    const horn = (path, rows) =>
      cord(
        'turn',
        path.map(([x, ...a]) => [s * x, ...a]),
        'head',
        (i, j, k) => [rows[k][0] + i * rows[k][2] * s, rows[k][1]],
        undefined,
        16
      );
    horn(antler, hornU);
    horn(
      [
        [68, 942, -5, 8],
        [85, 952, -5, 7],
        [92, 967, -3, 6],
        [88, 979, 1, 1],
      ],
      [
        [515, 66, 6],
        [524, 59, 4],
        [528, 45, 4],
        [524, 32, 1],
      ]
    );
    // Side hair covers the chart junction and extends over the nape.
    const profile = [
      [69, 54, 117],
      [79, 42, 139],
      [92, 37, 141],
      [120, 45, 143],
      [153, 48, 143],
      [175, 49, 144],
      [196, 50, 147],
      [215, 49, 149],
      [235, 52, 143],
      [251, 46, 135],
      [263, 55, 120],
    ];
    grid(
      'turn',
      26,
      32,
      (u, v) => {
        const y = mix(70, 261, v);
        const [, start, end] = sample(profile, y);
        const theta = (mix(start, end, u) * Math.PI) / 180;
        const [, w, front, back] = sample(sections, y);
        const edge = Math.sin(u * Math.PI) ** 0.5 * Math.sin(v * Math.PI) ** 0.33;
        const extra = edge * (12 + 3 * Math.sin(u * 9 + v * 17));
        const x = Math.sin(theta) * (w + extra);
        const depth =
          theta < Math.PI / 2
            ? face(Math.sin(theta) * w, y)[0][2]
            : mix(back, front, 0.5 + Math.cos(theta) * 0.5);
        return [
          [s * x, 1010 - y, depth + extra * Math.cos(theta)],
          [1094 + (u - 0.45) * 147 * Math.sin(v * 2.2 + 0.4), 100 + v * 111 - 15 * Math.sin(u * 3 + v * 2)],
          'head',
        ];
      },
      s > 0
    );
    for (let k = 1; k < 3; k++) {
      const path = [
        [73, 885 - k * 14, 62, 5],
        [94, 901 - k * 21, 37, 15],
        [102, 911 - k * 30, 0, 11],
        [92, 916 - k * 31, -48, 10],
        [73, 904 - k * 32, -87, 2],
      ];
      cord(
        'turn',
        path.map(([x, y, z, r]) => [s * x, y, z, r]),
        'head',
        (a, b, r, v) => [469 + v * 53, 105 + v * 29 + a * 9 + k * 8],
        [0, 1, 0]
      );
    }
    const edges = [
      [93, 200],
      [111, 192],
      [136, 186],
      [155, 186],
      [145, 193],
      [137, 205],
      [139, 218],
      [127, 220],
      [117, 227],
      [110, 239],
      [94, 236],
      [93, 200],
    ];
    const point = ([x, y], z = 0) => [s * (x + 1), 1010 - y, 29 - (x - 94) * 1.26 + z];
    for (const f of sides)
      grid(
        'turn',
        edges.length - 1,
        4,
        (u, v, c) => {
          const a = lerp([110, 211], edges[c], v);
          return [point(a, (1 - v) * f * 10), [438 + s * a[0], a[1]], 'head'];
        },
        s * f > 0
      );
    line(
      '#245369',
      'head',
      edges.slice(0, 4).map((v) => point(v, 1.7)),
      2.5
    );
    line(
      '#c17a40',
      'head',
      edges.slice(4, 11).map((v) => point(v, 1)),
      1.2
    );
    // Fine locks sit proud of the cheek and move with the skull.
    for (const [idx, lock] of [
      [
        [73, 882, 69, 11],
        [85, 844, 65, 12],
        [80, 817, 67, 9],
        [77, 795, 64, 8],
        [83, 774, 51, 6],
        [94, 766, 42, 1],
      ],
      [
        [85, 863, 51, 10],
        [93, 827, 45, 9],
        [90, 787, 42, 10],
        [96, 763, 36, 8],
        [94, 742, 34, 6],
        [80, 731, 42, 1],
      ],
      [
        [78, 899, 23, 12],
        [108, 874, 15, 9],
        [125, 862, 9, 6],
        [142, 864, 4, 4],
        [147, 874, 0, 0.4],
      ],
      [
        [83, 884, 10, 13],
        [103, 865, -4, 11],
        [133, 852, -19, 6],
        [145, 840, -26, 3],
        [145, 833, -32, 0.5],
      ],
    ].entries())
      cord(
        'turn',
        lock.map(([x, y, z, r]) => [s * x, y, z, r, r * 0.7]),
        'head',
        (i, j, r, v) => [438 + s * (83 + 8 * i), 119 + v * (idx < 2 ? 49 : 31)]
      );
    hair(s);
  }
  line(
    'turn',
    'head',
    [
      [11, 931, 5, 5],
      [9, 947, 12, 4],
      [-3, 958, 20, 3],
      [-18, 961, 22, 2],
      [-33, 951, 19, 0.5],
    ],
    2,
    paint(445, 95)
  );
}
function hair(s) {
  const id = 'plait.' + side(s),
    width = [25, 27, 25, 23, 21, 19, 18, 16, 17];
  const centers = width.map((_, i) => [s * (87 + i * 5), 818 - i * 26, -66 - i * 6]);
  const bind = family(id, 'head', centers);
  // Interlaced strands follow the same 8-bend chain. Sample silver
  // over/under locks from the near plait on the original standing plate.
  const strip = [
    [0, 262, 237],
    [0.24, 238, 257],
    [0.52, 209, 278],
    [0.8, 182, 300],
    [1, 160, 315],
  ];
  for (let k = 0; k < 3; k++) {
    const path = Array.from({ length: 49 }, (_, i) => {
      const t = i / 6,
        a = (i * Math.PI) / 8 + (k * tau) / 3;
      const center = lerp(centers[Math.floor(t)], centers[Math.min(8, Math.ceil(t))], t % 1);
      const b = width[Math.floor(t)];
      return [
        center[0] + Math.cos(a) * b * 0.47,
        center[1],
        center[2] + Math.sin(a * 2) * b * 0.33,
        b * 0.59,
        b * 0.56,
      ];
    });
    cord(
      'courier',
      path,
      (i) => bind(i / 6),
      (i, j, r, v) => {
        const [, x, y] = sample(strip, v);
        return [x + i * 6 + 3 * k - 4, y + i * 6];
      },
      undefined,
      8
    );
  }
  const base = centers.at(-1),
    tip = id + 8;
  const world = ([x, y, z, ...d]) => [base[0] + s * x, base[1] + y, base[2] + z, ...d];
  cord(
    'courier',
    [
      [0, 9, 0, 14],
      [0, 7, 0, 20],
      [0, -6, 0, 20],
      [0, -9, 0, 13],
    ].map(world),
    tip,
    (i, j, r, v) => [143 - 8 * v + i * 4, 320 + 14 * v + i * 2]
  );
  line(
    '#b41e2a',
    tip,
    [
      [0, -8, 0, 7],
      [18, -15, 1, 5],
      [30, -35, -3, 2],
    ].map(world)
  );
  line(
    '#ad1d23',
    tip,
    [
      [0, -7, 2, 7],
      [-16, -15, 6, 6],
      [-23, -29, 5, 0.7],
    ].map(world)
  );
  for (const k of [-1, 0, 1]) {
    cord(
      'courier',
      [
        [0, -8, 0, 8],
        [4 + k * 8, -20, -6, 13],
        [9 + k * 11, -38, -11, 14],
        [7 + k * 12, -55, -17, 11],
        [-3 + k * 10, -65 + k * 4, -24, 6],
        [-17 + k * 7, -65 + k * 9, -30, 1],
      ].map(world),
      tip,
      (i, j, r, v) => [103 + 9 * i, 347 + v * 30]
    );
  }
  // The trademark scarlet ties sit high, around the gathered side hair.
  const knot = [s * 111, 896, -45];
  const knotPoint = ([x, y, z, r]) => [knot[0] + s * x, knot[1] + y, knot[2] + z, r];
  for (const k of sides) {
    cord(
      'courier',
      [
        [0, 0, 0, 7],
        [3, k * 8, k * 13, 12],
        [7, k * 16, k * 28, 16],
        [4, k * 24, k * 31, 12],
        [0, k * 28, k * 32, 1],
      ].map(knotPoint),
      'head',
      (i, j, r, v) => [329 - v * 21, 107 + i * 5 + v * 6],
      [0, 1, 0]
    );
  }
  cord(
    'courier',
    [
      [0, -4, -1, 8],
      [6, -25, -24, 12],
      [12, -39, -36, 10],
      [18, -56, -45, 1],
    ].map(knotPoint),
    'head',
    (i, j, r, v) => [329 - v * 21, 108 + i * 6 + v * 6]
  );
}
