// Offline review material. Nothing here is required for playback.
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { run, out } from './stage.mjs'

const here = join(out, 'proof')
mkdirSync(here, { recursive: true })
const library = join(out, 'library')
const parts = JSON.parse(readFileSync(join(out, 'assembled-parts.json')))
const render = (file, dest, width, height, ms, ...args) =>
  run(
    'render-qa',
    file,
    '--out',
    dest,
    '--width',
    String(width),
    '--height',
    String(height),
    '--upscale',
    '1',
    '--gif-frames',
    '0',
    '--seek-ms',
    String(ms),
    ...args,
  )

for (const part of parts) {
  const dir = join(library, part.id)
  const dest = join(here, part.id)
  for (const key of ['media', 'pack', 'scene']) run('check', join(dir, part[key]))
  render(join(dir, part.scene), dest, 640, 384, 0, '--transparent')
  copyFileSync(join(dest, 'scroll-day.png'), join(dir, 'preview.png'))
}
for (const name of ['bianhe', 'bianhe-particles', 'bianhe-gallery']) {
  const file = join(out, name + '.vxc')
  const log = run('check', file)
  writeFileSync(join(here, name + '.log'), log)
  const info = JSON.parse(run('inspect', file, '--summary', '--json'))
  writeFileSync(join(here, name + '.json'), JSON.stringify(info, null, 2) + '\n')
  const gallery = name === 'bianhe-gallery'
  const shots = gallery ? [0, 6000] : [1450, 10600, 20900, 37500]
  for (const ms of shots) {
    const dest = join(here, name + '-' + ms)
    render(file, dest, 1952, 804, ms, '--preset', 'scroll')
    if (!gallery && !JSON.parse(readFileSync(join(dest, 'sprite-qa.json'))).passed)
      throw Error(name + ': sprite QA failed')
  }
  console.log(name, info.counts)
}
