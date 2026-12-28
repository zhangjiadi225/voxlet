// Build a source library alongside the scene. Shell out to the same CLI a
// user can run on an individual prop. Never overwrite a revised entity.
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { here, run, out } from './stage.mjs'
import { regions } from './regions.mjs'

const folder = join(out, 'library')
if (existsSync(folder))
  throw Error(
    'Keep the existing library and edits. Use a fresh output directory for a new split, or run assemble.mjs to reuse it.',
  )
const { sections } = regions(join(here, 'art/bianhe.png'))
if (sections.reduce((n, p) => n + p.pixels, 0) !== 1953 * 805) throw Error('Incomplete partition')
// Opaque bounds (alpha >= 128) on the original 1920 x 819 canvas.
const cargo = { id: 'barge', title: '漕船船体', left: 54, top: 58, right: 1888, bottom: 773 }
const save = (name, object) => writeFileSync(name, JSON.stringify(object, null, 2) + '\n')

function importPart(p) {
  const { id, left, right, top, bottom } = p
  const dir = join(folder, id)
  const work = join(out, 'stencils', id)
  const marker = join(dir, 'part.json')
  mkdirSync(dir, { recursive: true })
  mkdirSync(work, { recursive: true })
  const t = performance.now()
  let source = 'art/barge.png'
  if (id !== 'barge') {
    // First extract our label via the native depth splitter. A second,
    // single-layer import trims transparent columns as well as rows.
    run(
      'dissect-layers',
      '--from-image',
      'art/bianhe.png',
      '--id',
      id,
      '--bg-tolerance',
      '0',
      '--auto-layers',
      '2',
      '--depth-cmd',
      'node depth.mjs ' + id,
      '--out-pack',
      join(work, 'layers'),
      '--out-scene',
      join(work, 'stage'),
    )
    run(
      'dissect-layers',
      '--layer',
      'part:' + join(work, 'layers/cards/front.png') + ':0:0:32',
      '--id',
      id,
      '--bg-tolerance',
      '0',
      '--out-pack',
      join(work, 'crop'),
      '--out-scene',
      join(work, 'view'),
    )
    source = join(work, 'crop/cards/part.png')
    const png = readFileSync(source)
    if (png.readUInt32BE(16) !== right - left || png.readUInt32BE(20) !== bottom - top)
      throw Error('Native crop did not match region ' + id)
  }
  const media = id + '.vxasset'
  run(
    'image',
    'dissect',
    source,
    '--out',
    join(dir, media),
    '--id',
    id,
    '--entity',
    id,
    '--anchor',
    'top-left',
    '--tag',
    'bianhe',
  )
  if (id === 'barge') {
    // A tiny amount of residual alpha becomes visible black dots when the
    // renderer enforces a minimum splat radius. Let the native sprite pass
    // resample in premultiplied color and threshold alpha before splitting.
    run(
      'dissect-sprite',
      source,
      '--id',
      id,
      '--grid',
      '1x1',
      '--target-height',
      '193',
      '--pixelize-mode',
      'lanczos',
      '--bg-tolerance',
      '0',
      '--out-pack',
      join(work, 'hull'),
      '--out-scene',
      join(work, 'view'),
    )
    source = join(work, 'hull/cards/barge_f00.png')
  }
  const step = id === 'barge' ? 4 : ['river', 'street', 'north_bank'].includes(id) ? 2 : 1
  const request = {
    mode: 'split',
    entity_id: id,
    license: 'Non-commercial demonstration',
    input: {
      kind: 'layers',
      layers: [source],
      max_edge: id === 'barge' ? 480 : Math.ceil(Math.max(right - left, bottom - top) / step),
    },
  }
  const project = join(dir, 'editable')
  const result = JSON.parse(run('entity', 'edit', project, '--request', JSON.stringify(request)))
  const rep = result.build.representations.dots
  const { layer0 } = JSON.parse(readFileSync(join(project, rep.asset.locations_path))).parts
  const count = result.source_point_counts.layer0.ink
  if (step === 1 && count !== p.pixels) throw Error('Lost samples: ' + id)
  const manifest = {
    ...p,
    media,
    step,
    canvas: result.canvas,
    points: count,
    partial_alpha: result.partial_alpha,
    revision: result.revision,
    rig: rep.asset.rig_id,
    surface: layer0.surfel_id,
    offset: layer0.rest_origin,
    pack: 'editable/' + rep.asset.pack_path,
    scene: 'editable/' + rep.vxc_path,
  }
  for (const key of ['media', 'pack', 'scene']) run('check', join(dir, manifest[key]))
  save(marker, manifest)
  console.log(id, count + ' particles', Math.round(performance.now() - t) + ' ms')
  return manifest
}
const catalog = [cargo, ...sections].map(importPart)
save(join(folder, 'index.json'), catalog)
console.log(catalog.length + ' objects, ' + catalog.reduce((n, p) => n + p.points, 0) + ' points')
