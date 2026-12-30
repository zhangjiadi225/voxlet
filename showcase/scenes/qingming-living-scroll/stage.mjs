// The artwork's foot points are in screen pixels. A front orthographic view
// maps X,Z into the drawing, leaving Y available for physical depth testing.
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { join, resolve } from 'node:path'

export const here = fileURLToPath(new URL('.', import.meta.url))
export function artwork(name) {
  const root = process.env.VOXLET_ARTWORK_DIR
  if (!root) throw Error('Set VOXLET_ARTWORK_DIR to rebuild the scroll from local art. For playback use bianhe-particles.vxc.')
  return resolve(root, 'showcase/scenes/qingming-living-scroll/art', name + '.png')
}
const cli = resolve(process.env.VOXLET_BIN || join(here, '../../../target/debug/voxlet'))
export const out = resolve(process.argv[2] || join(here, '../../../target/hongqiao/scene'))
mkdirSync(out, { recursive: true })
export function run(...args) {
  return execFileSync(cli, args, { cwd: here, stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8' })
}
function json(file, value) {
  writeFileSync(
    join(out, file),
    JSON.stringify(value, (_, v) => (typeof v === 'number' ? +v.toFixed(6) : v)),
  )
}
const meta = {
  id: 'bianhe',
  author: 'Voxlet',
  description: 'A day on the Bian River. Northern Song, Kaifeng. Non-commercial study.',
}
const pack = {
  meta: {
    ...meta,
    name: 'Bianhe · 汴河行旅',
    version: '1.0.0',
    license: 'Non-commercial demonstration',
    tags: ['pixel', 'scroll'],
  },
  cards: [],
  rigs: [],
}
const actors = []
const placed_cards = []
export const S = 0.2
export const world = (x, y, d) => [(x - 976.5) * S, d, (805 - y) * S]
const local = (x = 0, y = 0, d = 0) => [x * S, d, -y * S]
const roll = (a) => [Math.sin(a / 2), 0, 0, Math.cos(a / 2)]
const sizes = new Map()
function card(id, file, w, h, pivot, frames = []) {
  sizes.set(id, [w * S, h * S])
  pack.cards.push({ id, file, frames, pivot_uv: pivot, facing: 'CameraBillboardYaw', true_color: true })
}
export function grid(id, palette, frames, pivot = [0.5, 0]) {
  const folder = 'parts/' + id
  json(id + '.json', { id, frames, palette, padding: 1, fps: 10 })
  run(
    'craft-pixel',
    join(out, id + '.json'),
    '--out-pack',
    join(out, folder),
    '--out-scene',
    join(out, folder, 'scene'),
  )
  const part = JSON.parse(readFileSync(join(out, folder, 'pack.json'))).cards[0]
  const paths = (part.frames.length ? part.frames : [part.file]).map((p) => folder + '/' + p)
  const w = frames[0][0].length,
    h = frames[0].length
  card(id, paths[0], w + 2, h + 2, [(pivot[0] * w + 1) / (w + 2), (pivot[1] * h + 1) / (h + 2)], paths)
}
export function bone(id, art, x = 0, y = 0, depth = 0, parent = null, scale = 1, angle = 0) {
  const visual = art
    ? { PixelCard: { card_id: art, size_voxels: sizes.get(art).map((n) => n * scale) } }
    : 'Empty'
  return {
    id,
    visual,
    parent_index: parent,
    rest_offset: local(x, y, depth),
    rest_rotation_quat: roll(angle),
    rest_scale: [1, 1, 1],
  }
}
export const track = (id, keyframes) => ({ bone_id: id, keyframes })
export const move = (t, x, y, d = 0, angle = 0, easing = 'Linear') => ({
  t,
  translation: local(x, y, d),
  rotation_quat: roll(angle),
  easing,
})
export const cel = (t, frame) => ({ t, frame_index: frame, easing: 'StepHold' })
export const cycle = (count, choose = (i) => i) =>
  Array.from({ length: count + 1 }, (_, i) => cel(i / count, choose(i % count)))
export function rig(id, bones, ms, tracks, clip = 'play') {
  const name = id + '.rig.json'
  json(name, {
    id,
    walk_reference_speed: 8,
    bones,
    clips: [{ id: clip, duration_ms: ms, mode: 'Loop', art_tick_hz: 0, tracks }],
  })
  pack.rigs.push(name)
}
export function place(id, role, rig_id, x, y, d, scale = 1, phase = 0, clip = 'play') {
  actors.push({
    id,
    role_tag: role,
    rig_id,
    initial_position: world(x, y, d),
    initial_yaw: 0,
    scale,
    surface_mode: 'Free3D',
    outline_group: actors.length + 1,
    behavior: { Stationary: { clip_id: clip, phase_offset_ms: Math.round(phase) } },
  })
}

// Each moving actor starts at the anchor sampled at its own phase. Rebase
// the first (linear root) track, keeping local joints and shared art intact.
export function journey(id, role, base, bones, ms, tracks, clip, phase) {
  const [travel, ...poses] = tracks
  const keys = travel.keyframes
  const t = phase / ms
  const i = keys.findIndex((k) => k.t > t)
  const a = keys[i - 1],
    b = keys[i]
  const f = b.easing === 'StepHold' ? 0 : (t - a.t) / (b.t - a.t)
  const offset = a.translation.map((v, j) => v + (b.translation[j] - v) * f)
  const relative = keys.map((k) => ({ ...k, translation: k.translation.map((v, j) => v - offset[j]) }))
  rig(id, bones, ms, [track(travel.bone_id, relative), ...poses], clip)
  const [x, y, d] = base
  place(id, role, id, x + offset[0] / S, y - offset[2] / S, d + offset[1], 1, phase, clip)
}
function png(id, file, pivot = [0, 0]) {
  const header = readFileSync(join(out, file))
  card(id, file, header.readUInt32BE(16), header.readUInt32BE(20), pivot)
}
export function scenery() {
  for (const name of ['bianhe', 'barge'])
    copyFileSync(artwork(name), join(out, name + '.png'))
  png('bianhe', 'bianhe.png')
  png('barge', 'barge.png')
  function layer(card_id, y, d) {
    placed_cards.push({
      card_id,
      position: world(0, y, d),
      size_voxels: sizes.get(card_id),
      yaw: 0,
      pitch: 0,
      wind_phase: 0,
      wind_amplitude: 0,
      outline_group: 0,
    })
  }
  layer('bianhe', 805, 42)
  for (const [name, d] of [
    ['quay', 18],
    ['near', -24],
  ]) {
    run(
      'dissect-layers',
      '--from-image',
      artwork('bianhe'),
      '--bg-tolerance',
      '0',
      '--auto-layers',
      '2',
      '--depth-cmd',
      'node depth.mjs ' + name,
      '--id',
      name,
      '--out-pack',
      join(out, name),
      '--out-scene',
      join(out, name, 'scene'),
    )
    png(name, name + '/cards/front.png')
    const layers = JSON.parse(readFileSync(join(out, name, 'rigs', name + '_rig.rig.json'))).bones
    const front = layers.find((b) => b.id === 'layer_front')
    const unit = 1953 / front.visual.PixelCard.size_voxels[0]
    layer(name, 805 - Math.round(front.rest_offset[2] * unit), d)
  }
}
export function finish() {
  const camera = (id, name, x, y, h) => ({
    id,
    name,
    target: world(x, y, 0),
    yaw_rad: 0,
    pitch_rad: 0,
    ortho_height_voxels: h * S,
  })
  const views = [
    camera('scroll', '汴河长卷', 976.5, 402.5, 804),
    camera('bridge', '虹桥落桅', 1270, 243, 480),
    camera('market', '桥市行旅', 607, 520, 540),
    camera('wharf', '西岸船埠', 487, 271, 500),
  ]
  // In the optional 16:9 tour follow the descending mast, the boat's exit
  // on the left and the caravan. The default panorama stays fixed.
  const tour = [
    [0, 1252, 296, 580],
    [3600, 1212, 225, 438],
    [7600, 1136, 235, 462],
    [12600, 939, 317, 617],
    [17000, 552, 322, 604],
    [20800, 520, 502, 563],
    [23600, 455, 566, 464],
    [29200, 798, 365, 704],
    [33500, 1058, 391, 765],
    [38500, 1252, 296, 580],
    [40000, 1252, 296, 580],
  ]
  json('pack.json', pack)
  json('scene.json', {
    meta: { ...meta, title: '汴河虹桥 · 行旅与漕运' },
    packs: ['pack.json'],
    actors,
    placed_cards,
    environment: {
      world_min: [-360, -60, -100],
      world_max: [360, 60, 225],
      base_ground_z: 0,
      water: null,
      wind_strength: 0,
    },
    camera_presets: views,
    scroll_tour: tour.map(([time_ms, x, y, h]) => ({
      time_ms,
      target: world(x, y, 0),
      ortho_height_voxels: h * S,
      yaw_rad: 0,
      pitch_rad: 0,
      easing: 'EaseInOutSine',
    })),
  })
  console.log(
    actors.length +
      ' actors, ' +
      pack.rigs.length +
      ' rigs, ' +
      pack.cards.length +
      ' cards, ' +
      pack.cards.reduce((n, c) => n + Math.max(1, c.frames.length), 0) +
      ' drawings',
  )
  run('build', join(out, 'scene.json'), '--compact', '--out', join(out, 'bianhe.vxc'))
  run('check', join(out, 'bianhe.vxc'))
  console.log('Checked ' + join(out, 'bianhe.vxc'))
}
