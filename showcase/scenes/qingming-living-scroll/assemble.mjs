// Reuse the animation tracks but replace every piece of scenery, including
// the moving hulls, with native point surfaces. No scenery cards are loaded.
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { run, out, world, S } from './stage.mjs'
import { gallery } from './gallery.mjs'

const read = (file) => JSON.parse(readFileSync(join(out, file)))
const write = (file, value) => writeFileSync(join(out, file), JSON.stringify(value, null, 2) + '\n')
const parts = read('library/index.json')
// The catalogue is a snapshot of the split. A later point edit can move
// the active pack to a different revision. Resolve it at assembly time.
for (const part of parts) {
  const { asset, vxc_path } = read('library/' + part.id + '/editable/entity-build.json').representations.dots
  part.pack = 'editable/' + asset.pack_path
  part.scene = 'editable/' + vxc_path
}
write('assembled-parts.json', parts)
const scene = read('scene.json')
const pack = read('pack.json')
const removed = new Set([...scene.placed_cards.map((c) => c.card_id), 'barge'])
scene.placed_cards = []
pack.cards = pack.cards.filter((c) => !removed.has(c.id))
scene.meta.id = 'bianhe-particles'
scene.meta.title += ' · 粒子场景'
scene.packs = ['particle-pack.json']
scene.extra_surfel_bindings = []
for (const part of parts) {
  scene.packs.push('library/' + part.id + '/' + part.pack)
  if (part.id === 'barge') {
    // Attach the same surface twice, to different hull bones. Convert each
    // lower-left card anchor to the imported surface's local origin.
    for (const id of ['grain_barge', 'ferry']) {
      const file = id + '.rig.json'
      const rig = read(file)
      const hull = rig.bones.find((b) => b.id === 'hull')
      const [w, h] = hull.visual.PixelCard.size_voxels
      const [sx, sz] = [w / 1920, h / 819]
      hull.visual = 'Empty'
      hull.rest_scale = [sx, sx, sz].map((v) => v * part.step)
      hull.rest_offset = [((part.left + part.right) / 2) * sx, 0, h - ((part.top + part.bottom) / 2) * sz]
      write('particles-' + file, rig)
      pack.rigs[pack.rigs.indexOf(file)] = 'particles-' + file
      scene.extra_surfel_bindings.push({
        rig_id: id,
        surfel_id: part.surface,
        root_bone_id: hull.id,
        inverse_bind_matrices: [],
      })
    }
    continue
  }
  const { id, rig, left, top, right, bottom, depth, step } = part
  scene.actors.push({
    id: 'prop_' + id,
    role_tag: 'scenery',
    rig_id: rig,
    initial_position: world((left + right) / 2, (top + bottom) / 2, depth),
    initial_yaw: 0,
    scale: S * step,
    surface_mode: 'Free3D',
    outline_group: scene.actors.length + 1,
    behavior: { Stationary: { clip_id: '__rest', phase_offset_ms: 0 } },
  })
}
write('particle-pack.json', pack)
function build(name, recipe) {
  const file = name + '.json'
  write(file, recipe)
  const output = join(out, name + '.vxc')
  run('build', join(out, file), '--compact', '--out', output)
  run('check', output)
  console.log(
    'Checked',
    output,
    recipe.actors.length + ' actors, ' + (recipe.placed_cards?.length ?? 0) + ' scenery cards',
  )
}
build('bianhe-particles', scene)
build('bianhe-gallery', gallery(parts, scene))
