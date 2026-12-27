import { bone, cel, cycle, grid, journey, move, place, rig, track } from './stage.mjs'
import { person } from './people.mjs'
import { frames, ink, paper } from './pixels.mjs'

// Screen coordinates of the barge's lower-left anchor. The ship and crew
// share the vessel root. A second shallower barge follows half a cycle later.
const voyage = [
  [0, 1200, 432],
  [2, 1126, 421],
  [5, 1020, 405],
  [8, 904, 392],
  [13, 635, 388],
  [17, 363, 373],
  [23, 15, 353],
  [30, -540, 346],
  [30.1, 2020, 468],
  [35, 1590, 461],
  [38, 1350, 447],
  [40, 1200, 432],
]
function at(s) {
  const i = voyage.findIndex(([t]) => t >= s)
  if (i === 0) return voyage[0].slice(1)
  const [t0, x0, y0] = voyage[i - 1],
    [t1, x1, y1] = voyage[i]
  const f = (s - t0) / (t1 - t0)
  return [x0 + (x1 - x0) * f, y0 + (y1 - y0) * f]
}
function tools() {
  for (const [id, length, width] of [
    ['mast', 108, 5],
    ['pole', 77, 3],
  ]) {
    const p = paper(width, length)
    for (let i = 0; i < width; i++)
      p.line(i, 0, i, length - 1, i === 0 || i === width - 1 ? 'k' : i === 1 ? 'M' : 'G')
    if (id === 'mast') for (const y of [3, 6, 42, 44, 89, 91]) p.line(0, y, width - 1, y, 'g')
    grid(id, ink, [p.finish()], [0.5, id === 'mast' ? 0 : 0.71])
  }
  grid(
    'wake',
    ink,
    frames(10, (phase, i) => {
      const p = paper(83, 17)
      for (let j = 0; j < 4; j++) {
        const rad = 4 + ((i * 2 + j * 7) % 21)
        for (let a = 0; a < 6.28; a += 0.04) {
          if (Math.sin(a * 4 + phase + j) < -0.22) continue
          p.dot(29 + rad * Math.cos(a), 8 + rad * 0.25 * Math.sin(a), j === 0 ? 'w' : j === 1 ? 'W' : 'V')
        }
        const x = 43 + 9 * j + Math.cos(phase + j) * 4
        p.line(x, 12 - j, x + 5, 11 - j, j % 2 ? 'V' : 'W')
      }
      return p.finish()
    }),
    [0.35, 0.5],
  )
  // Follow the visible keel, tapering the shadow and foam at the stern.
  const keel = [
    [7, 79],
    [15, 92],
    [35, 97],
    [81, 93],
    [128, 83],
    [168, 71],
    [207, 57],
    [230, 42],
  ]
  grid(
    'waterline',
    { ...ink, q: '8a8865', Q: '73755c' },
    frames(8, (phase, i) => {
      const p = paper(240, 106)
      for (let j = 1; j < keel.length; j++) {
        const [u, v] = keel[j - 1],
          [x, y] = keel[j]
        p.line(u, v, x, y, 'q', 3)
        p.line(u, v, x, y, 'Q', 1)
        for (let a = u; a < x; a += 2) {
          const h = v + ((y - v) * (a - u)) / (x - u)
          if (Math.sin(a * 0.24 - phase) > 0.04) p.line(a, h + 2, a + 1, h + 2, 'W')
          if ((i + a) % 7 === 0) p.line(a, h + 4, a + 3, h + 4, 'V')
        }
      }
      return p.finish()
    }),
  )
  const goods = paper(41, 21)
  for (let i = 0; i < 3; i++)
    goods.stamp(1 + 12 * i, 7 - 2 * i, [
      '...kkgggkk...',
      '..kMYWYYyGk..',
      '.kMMYgYYYyGk.',
      '.kYYYgMMMyyk.',
      'kggggkgGGGGgk',
      'kMYYygMMyyGGk',
      'kYYMygyyyGGgk',
      'kgGGggGGGgggk',
      '.kkkkkkkkkkk.',
    ])
  grid('bundles', ink, [goods.finish()])
}

// The upper end belongs to the helper at the rail, the lower one to the
// moving foredeck. Pay out to the boat then gather the slack clear of the mast.
function cable() {
  const n = 74
  const drawings = Array.from({ length: n + 1 }, (_, i) => {
    const s = i / 10
    const [x, y] = at(s)
    const p = paper(252, 192)
    const amount = Math.max(0, Math.min(1, s / 1.1, (n - i) / 13))
    const dx = ((x + 120 - 1212) * amount) / 1.6,
      dy = ((y - 78 - 85) * amount) / 1.6
    let a = 126,
      b = 0
    for (let j = 1; j <= 28; j++) {
      const t = j / 28
      const u = 126 + dx * t - 10 * amount * t * (1 - t),
        v = dy * t
      p.line(a, b, u, v, 'g')
      p.line(a + 1, b, u + 1, v, j % 2 ? 'M' : 'Y')
      a = u
      b = v
    }
    p.stamp(122, 0, ['..gggg..', '.gMYYyg.', 'gMg..gyg', 'gMg..gyg', '.gyggyg.', '..gggg..'])
    return p.finish()
  })
  grid('hawser', ink, drawings, [0.5, 1])
  const keys = drawings.map((_, i) => cel(i / 400, i))
  keys.push(cel(1, 0))
  rig('hawser', [bone('line', 'hawser', 0, 0, 0, null, 1.6)], 40000, [track('line', keys)], 'lower')
  place('bridge_line', 'rope', 'hawser', 1212, 85, -32, 1, 0, 'lower')
}

// The mast and the two halyards use the same angle keys. The lines change
// length as the crew pays out rope, while the pivot stays fixed on deck.
function rigging(add) {
  const angles = [
    [0, 1.12],
    [1, 1.12],
    [2, 0.96],
    [3, 0.81],
    [4, 0.68],
    [5.25, 0.5],
    [23, 0.5],
    [27, 0.92],
    [29, 1.12],
    [40, 1.12],
  ]
  const mast = [],
    lines = [],
    drawings = []
  for (let i = 1; i < angles.length; i++) {
    const [s0, a0] = angles[i - 1],
      [s1, a1] = angles[i]
    const count = a0 === a1 ? 1 : Math.ceil((s1 - s0) * 8)
    for (let j = 0; j < count; j++) {
      const t = (s0 + ((s1 - s0) * j) / count) / 40
      const a = a0 + ((a1 - a0) * j) / count
      mast.push(move(t, 0, 0, 0, a - Math.PI / 2))
      lines.push(cel(t, drawings.length))
      const p = paper(158, 132)
      const x = 10 + 128 * Math.cos(a),
        y = 126 - 128 * Math.sin(a)
      p.line(x, y, 23, 103, 'g')
      p.line(x + 1, y, 24, 103, 'M')
      p.line(x, y, 58, 92, 'g')
      p.line(58, 92, 91, 100, 'g')
      drawings.push(p.finish())
    }
  }
  mast.push({ ...mast[0], t: 1 })
  lines.push(cel(1, 0))
  grid('rigging', ink, drawings)
  add('folding_mast', 'mast', 163, -73, -0.5, 2, mast)
  add('halyards', 'rigging', 265, -64, -0.53, 1.5, lines)
}

function transport(main) {
  const id = main ? 'grain_barge' : 'ferry'
  const scale = main ? 1 : 0.6
  const bones = [bone('vessel'), bone('hull', 'barge', 0, 0, 0, 0, 0.25 * scale)]
  // Pass behind the bridge only after lowering the mast. On the approach
  // from the right, wait for the boat to clear the tree before coming forward.
  const motion = voyage.map(([s, x, y]) => {
    const front = main && (s <= 5 || s === 40)
    return move(
      s / 40,
      x - 976,
      y - 400 + (main ? 0 : -58),
      front ? -51 : 0,
      0,
      s === 30.1 ? 'StepHold' : 'Linear',
    )
  })
  const tracks = [track('vessel', motion)]
  function add(name, sprite, x, y, d, size, keys) {
    bones.push(bone(name, sprite, x * scale, y * scale, d, 0, size * scale))
    tracks.push(track(name, keys))
  }
  function repeat(name, sprite, x, y, d, size, n, periods, phase = 0) {
    add(
      name,
      sprite,
      x,
      y,
      d,
      size,
      cycle(periods * n, (i) => (i + phase) % n),
    )
  }
  repeat('bow_wave', 'wake', 47, -13, 0.4, 2.4, 10, 35)
  repeat('wake', 'wake', 265, -37, 0.4, 1.6, 10, 27, 4)
  repeat('stern_wave', 'wake', 430, -119, 0.4, 2, 10, 32, 7)
  repeat('foam', 'waterline', 240, 7, 0.25, 2, 8, 40)
  repeat('splash', 'wake', 80, 4, -1.2, 1.25, 10, 20, 2)
  bones.push(bone('cargo', 'bundles', 273 * scale, -65 * scale, -0.82, 0, 1.56 * scale))
  repeat('pilot', 'punter', 72, -52, -0.8, 1.82, 8, 20)
  add(
    'punt',
    'pole',
    0,
    0,
    -1.1,
    1.74,
    Array.from({ length: 161 }, (_, i) => {
      const t = i / 160,
        reach = (1 - Math.cos((i * Math.PI) / 4)) / 2
      return move(t, (61 - 6 * reach) * scale, (-86 + 3 * reach) * scale, 0, 0.13 + 0.3 * reach)
    }),
  )
  if (main) {
    repeat('captain', 'signal', 134, -72, -0.75, 1.83, 8, 16, 1)
    repeat('mate', 'hauler', 198, -78, -0.65, 1.77, 8, 25, 2)
    repeat('deckhand', 'hand', 253, -95, -0.56, 1.76, 8, 25, 3)
    rigging(add)
  } else {
    repeat('passenger', 'signal', 192, -79, -0.7, 1.72, 8, 10)
  }
  journey(id, 'vessel', [976, 400, main ? 23 : 30], bones, 40000, tracks, 'passage', main ? 0 : 20000)
}

function current() {
  grid(
    'dapple',
    ink,
    frames(12, (phase, i) => {
      const p = paper(52, 11)
      for (let j = 0; j < 5; j++) {
        const t = phase + 2.3 * j
        const a = 6 + 8 * j + 3 * Math.cos(t)
        const y = 1 + j * 2
        const c = Math.sin(t) > 0.6 ? 'W' : Math.sin(t) > 0.05 ? 'V' : 'v'
        p.line(a, y, a + 3 + 3 * Math.sin(t), y, c)
      }
      return p.finish()
    }),
    [0.5, 0.5],
  )
  const bones = [],
    tracks = []
  for (let i = 0; i < 56; i++) {
    const x = i < 22 ? 100 + ((i * 103) % 566) : 1020 + ((i * 173) % 906)
    const y = i < 22 ? 191 + ((i * 39) % 184) : 234 + ((i * 29) % 249)
    bones.push(bone('tile_' + i, 'dapple', x - 976, y - 400, 0, null, 1.1 + (i % 5) * 0.17))
    tracks.push(
      track(
        'tile_' + i,
        cycle(12, (k) => (k + i * 5) % 12),
      ),
    )
  }
  rig('current', bones, 2000, tracks)
  place('current', 'reflection', 'current', 976, 400, 37)
}
export function river() {
  tools()
  person('punter', { color: 'indigo', action: 'pole', hat: 'bun', left: true })
  person('signal', { color: 'cream', action: 'signal', hat: 'bun', left: true })
  person('hauler', { color: 'mist', action: 'haul', hat: 'scarf', left: true })
  person('hand', { color: 'rust', action: 'haul', hat: 'bun', left: true })
  transport(true)
  transport(false)
  cable()
  current()
}
