import { person } from './people.mjs'
import { bone, cycle, journey, move, place, rig, track } from './stage.mjs'

// On the sloped bridge the walking plane is the picture's X/Z plane.
// Keep depth independent so the front rail covers knees, not faces.
const lanes = {
  east: [
    [180, 895],
    [267, 750],
    [350, 680],
    [468, 617],
    [613, 522],
    [667, 395],
    [727, 336],
    [786, 301],
    [857, 246],
    [900, 184],
    [989, 132],
    [1089, 95],
    [1215, 67],
    [1308, 62],
    [1360, 39],
    [1372, -66],
  ],
  west: [
    [1438, -61],
    [1443, 42],
    [1420, 96],
    [1386, 124],
    [1325, 102],
    [1254, 88],
    [1193, 95],
    [1105, 122],
    [1032, 160],
    [961, 221],
    [901, 302],
    [854, 366],
    [780, 390],
    [736, 486],
    [680, 570],
    [583, 670],
    [524, 766],
    [459, 907],
  ],
}
const depth = (y) => 8 - y * 0.036
function pedestrian(id, options, lane, scale, phases, strides) {
  person(id, { ...options, left: lane === 'west', view: lane === 'east' ? 'back' : 'profile' })
  const route = lanes[lane]
  const dist = [0]
  for (let i = 1; i < route.length; i++) {
    const [x, y] = route[i],
      [a, b] = route[i - 1]
    dist.push(dist[i - 1] + Math.hypot(x - a, y - b))
  }
  // Reset only when both endpoints are outside the frame. Holding this
  // segment prevents any interpolation across the visible street.
  const path = route.map(([x, y], i) => move((0.998 * dist[i]) / dist.at(-1), x - 976, y - 400, depth(y)))
  path.push({ ...path[0], t: 1, easing: 'StepHold' })
  const body = bone('figure', id, 0, 0, 0, 0, scale * 1.12)
  const steps = cycle(strides * 8, (i) => i % 8)
  phases.forEach((seconds, i) =>
    journey(
      id + '_' + i,
      'pedestrian',
      [976, 400, 0],
      [bone('path'), body],
      40000,
      [track('path', path), track('figure', steps)],
      'walk',
      seconds * 1000,
    ),
  )
}
function resident(id, role, options, positions, duration) {
  person(id, options)
  rig(id, [bone('gesture', id)], duration, [track('gesture', cycle(8))], options.action)
  positions.forEach(([x, y, s, delay], i) =>
    place(id + '_' + i, role, id, x, y, depth(y), s * 1.12, delay, options.action),
  )
}
export function market() {
  pedestrian('dyer', { color: 'indigo', hat: 'cap', robe: true }, 'east', 1.56, [0.8, 10, 22.4, 32.3], 37)
  pedestrian('gardener', { color: 'tea', hat: 'straw', load: true }, 'east', 1.53, [3.2, 18.7, 35.5], 34)
  pedestrian('scribe', { color: 'cream', hat: 'bun', robe: true }, 'east', 1.42, [6.7, 14, 25.8, 38.6], 41)
  pedestrian('apprentice', { color: 'celadon', hat: 'scarf' }, 'east', 1.33, [5, 12.1, 20, 29.4], 44)
  pedestrian('clothier', { color: 'plum', hat: 'knots', robe: true }, 'east', 1.44, [8.5, 16.4, 27.5, 31], 40)
  pedestrian('porter', { color: 'mist', hat: 'scarf', load: true }, 'west', 1.6, [3.2, 18.8, 28.6, 36.2], 39)
  pedestrian('steward', { color: 'ink', hat: 'cap', robe: true }, 'west', 1.53, [0.3, 10, 21.4, 31], 37)
  pedestrian('messenger', { color: 'ochre', hat: 'bun' }, 'west', 1.36, [2, 8.6, 13, 24, 34.7], 42)
  pedestrian('potter', { color: 'cream', hat: 'straw' }, 'west', 1.41, [6, 14.5, 22.6, 27.4, 38], 39)
  pedestrian('weaver', { color: 'rust', hat: 'knots', robe: true }, 'west', 1.46, [11.3, 16.4, 25.7, 33.1], 38)
  resident(
    'shopkeeper',
    'merchant',
    { color: 'tea', action: 'trade', hat: 'scarf' },
    [
      [340, 581, 1.76, 170],
      [618, 495, 1.68, 1290],
      [700, 364, 1.43, 720],
      [879, 218, 1.32, 1850],
      [274, 89, 1.05, 345],
      [968, 154, 1.07, 120],
      [1760, 176, 1.28, 1890],
      [333, 807, 1.85, 1590],
    ],
    2500,
  )
  resident(
    'buyer',
    'shopper',
    { color: 'cream', action: 'watch', hat: 'cap', left: true, robe: true },
    [
      [390, 592, 1.67, 0],
      [665, 519, 1.54, 860],
      [902, 206, 1.42, 1820],
      [982, 155, 1.05, 1890],
      [1802, 202, 1.23, 1521],
      [378, 803, 1.78, 1347],
      [482, 94, 1.05, 864],
      [1557, 182, 1.25, 60],
    ],
    2000,
  )
  resident(
    'basket_seller',
    'merchant',
    { color: 'moss', action: 'trade', hat: 'straw', left: true },
    [
      [801, 517, 1.55, 0],
      [657, 747, 1.73, 1220],
      [468, 575, 1.67, 431],
      [213, 679, 1.65, 2200],
      [832, 328, 1.4, 600],
      [1690, 190, 1.29, 1530],
      [710, 129, 1.12, 2160],
    ],
    2500,
  )
  resident(
    'visitor',
    'shopper',
    { color: 'indigo', action: 'watch', hat: 'bun', robe: true },
    [
      [756, 548, 1.68, 743],
      [257, 667, 1.7, 1070],
      [616, 733, 1.75, 421],
      [796, 338, 1.35, 1650],
      [1650, 184, 1.14, 511],
      [675, 119, 1.07, 1631],
      [1075, 59, 1.1, 80],
      [1354, 50, 1.06, 519],
    ],
    2000,
  )
  resident(
    'child',
    'shopper',
    { color: 'rust', action: 'signal', hat: 'knots' },
    [
      [413, 617, 1.07, 0],
      [788, 562, 1.06, 1330],
      [669, 778, 1.14, 492],
      [733, 143, 0.8, 456],
      [1723, 193, 0.79, 732],
    ],
    1600,
  )
  resident(
    'dockhand',
    'lookout',
    { color: 'mist', action: 'lean', hat: 'bun', view: 'front' },
    [
      [953, 262, 1.52, 530],
      [1067, 160, 1.36, 1490],
      [1193, 106, 1.47, 150],
      [1253, 104, 1.48, 982],
      [1385, 135, 1.4, 0],
      [1459, 173, 1.44, 1005],
      [929, 585, 1.55, 70],
    ],
    2000,
  )
  resident(
    'helper',
    'lookout',
    { color: 'cream', action: 'lean', hat: 'scarf', left: true, view: 'front' },
    [
      [981, 226, 1.46, 1945],
      [1101, 140, 1.32, 310],
      [1221, 105, 1.51, 1491],
      [1286, 110, 1.41, 840],
      [1410, 149, 1.41, 140],
      [1494, 189, 1.28, 503],
      [1121, 576, 1.52, 2020],
    ],
    2500,
  )
  resident(
    'onlooker',
    'lookout',
    { color: 'rust', action: 'signal', hat: 'cap' },
    [
      [1014, 193, 1.36, 0],
      [1165, 116, 1.41, 428],
      [1311, 114, 1.41, 1264],
      [1435, 163, 1.39, 825],
      [901, 565, 1.5, 750],
    ],
    2000,
  )
}
