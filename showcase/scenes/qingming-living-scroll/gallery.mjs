// A second scene uses only the 32 surface packs. Each rigid part travels
// between its place in the scroll and one slot on the display table.
import { bone, track, world, S } from './stage.mjs'

const rows = [
  ['west_shops', 'teahouse', 'willow', 'north_stalls', 'awning', 'east_tree', 'east_shop', 'north_bank'],
  ['mooring', 'freighter', 'upper_stalls', 'bridge', 'river', 'barge', 'signpost', 'bough'],
  ['pier', 'banner', 'fruit', 'grain', 'west_parasol', 'bridge_parasol', 'south_stalls', 'east_parasol'],
  ['store', 'market', 'street', 'south_parasol', 'courtyard', 'pavilion', 'shop_parasol', 'roof_east'],
]

export function gallery(parts, { meta, camera_presets, environment }) {
  const scene = {
    meta: { ...meta, id: 'bianhe-gallery', title: '汴河 · 拆件与合卷' },
    packs: [],
    actors: [],
    extra_rigs: [],
    extra_surfel_bindings: [],
    environment,
    camera_presets: camera_presets.slice(0, 1),
  }
  const index = new Map(parts.map((p) => [p.id, p]))
  for (const [row, ids] of rows.entries()) {
    const cells = ids.map((id) => {
      const part = index.get(id)
      if (!part || !index.delete(id)) throw Error('Unexpected part ' + id)
      const [w, h] = part.canvas
      return { part, weight: Math.max(0.77, Math.min(2.3, w / h) ** 0.72) }
    })
    const unit = (1952 - 32) / cells.reduce((sum, c) => sum + c.weight, 0)
    let leftEdge = 16
    for (const { part, weight } of cells) {
      const { id, pack, surface, depth, canvas, left, right, top, bottom, step, offset } = part
      const width = weight * unit
      const rx = id === 'barge' ? 1443 : (left + right) / 2 + offset[0] * step
      const ry = id === 'barge' ? 331 : (top + bottom) / 2 - offset[2] * step
      const ratio = id === 'barge' ? 1 : step
      // A root translation is expressed in local point units. The actor
      // supplies the pixel-to-world conversion and the sampling step.
      const dx = (leftEdge + width / 2 - rx) / ratio
      const dz = (ry - 101 - row * 201) / ratio
      const scale = Math.min((width - 24) / canvas[0], 164 / canvas[1]) / ratio
      const shift = (rx / 1953 + row / 4) * 0.046
      const home = (t) => ({ t })
      const slot = (t) => ({ t, translation: [dx, 0, dz], scale: [scale, scale, scale] })
      const keys = [
        home(0),
        home(0.09 + shift),
        slot(0.31 + shift),
        slot(0.61 + shift),
        home(0.83 + shift),
        home(1),
      ]
      const rig_id = 'display_' + id
      scene.packs.push('library/' + id + '/' + pack)
      scene.extra_rigs.push({
        id: rig_id,
        bones: [bone('root')],
        walk_reference_speed: 8,
        clips: [
          { id: 'open', duration_ms: 12000, mode: 'Loop', art_tick_hz: 0, tracks: [track('root', keys)] },
        ],
      })
      scene.extra_surfel_bindings.push({
        rig_id,
        surfel_id: surface,
        root_bone_id: 'root',
        inverse_bind_matrices: [],
      })
      scene.actors.push({
        id,
        role_tag: 'scenery',
        rig_id,
        initial_position: world(rx, ry, depth ?? -28),
        initial_yaw: 0,
        scale: S * ratio,
        surface_mode: 'Free3D',
        outline_group: scene.actors.length + 1,
        behavior: { Stationary: { clip_id: 'open', phase_offset_ms: 0 } },
      })
      leftEdge += width
    }
  }
  if (index.size) throw Error('Missing gallery items: ' + [...index.keys()])
  return scene
}
