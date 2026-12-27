// The handler, rein and pack animal have a common path, but different
// stride lengths. The route begins under the tiled roof and exits below frame.
import { paper, frames, ink } from './pixels.mjs'
import { grid, bone, track, cycle, move, journey } from './stage.mjs'
import { person } from './people.mjs'

function mule(t) {
  const { line, stamp, dot, finish } = paper(60, 46)
  const bob = Math.round(Math.sin(t * 2))
  line(10, 43, 44, 43, 'z')
  // Four staggered hoof contacts, with the rear hock bending back.
  for (const [x, phi, side] of [
    [20, 0, -1],
    [39, 1.6, 1],
    [18, 3.14, -1],
    [42, 4.74, 1],
  ]) {
    const a = t + phi
    const toe = x + Math.round(5 * Math.sin(a)),
      height = 42 - Math.round(Math.max(0, Math.cos(a)) * 4)
    const knee = x + side * 2 + Math.round(2 * Math.sin(a))
    line(x, 25, knee, 34, 'k', 2)
    line(knee, 34, toe, height, 'k', 1)
    line(x, 25, knee, 33, phi < 2 ? 'g' : 'm', 1)
    line(knee, 34, toe, height - 2, 'P')
    line(toe - 2, height, toe + 1, height, 'k', 1)
    dot(toe - 1, height - 1, 'z')
  }
  const tail = 35 + Math.round(Math.sin(t) * 2)
  line(43, 20, 49, 27 + bob, 'K', 1)
  line(49, 26 + bob, 51, tail, 'k', 1)
  line(51, tail, 49, tail + 3, 'h', 1)
  line(19, 23 + bob, 40, 23 + bob, 'k', 7)
  line(19, 23 + bob, 40, 23 + bob, 'g', 6)
  line(18, 21 + bob, 41, 21 + bob, 'm', 4)
  line(20, 24, 14, 15 + bob, 'k', 5)
  line(20, 24, 14, 15 + bob, 'm', 3)
  stamp(2, 5 + bob, [
    '.........kk...kk',
    '.........kpk.kpk',
    '..........kpkpk.',
    '..........kKkKk.',
    '.......kkkkhhkk.',
    '......kMPmmppKk.',
    '.....kPmmwkhpKk.',
    '....kPymmhkpgk..',
    '...kPymmmmgkgk..',
    '..kllgmmmgkgk...',
    '.klPlYgggkgk....',
    '.khPplgkkgk.....',
    '.klpppk..gk.....',
    '..kkkk...gk.....',
  ])
  // Layered textile, paired panniers, top bundles, wooden straps.
  stamp(18, 6 + bob, [
    '.........kkkkkkk..........',
    '.....kkkkMYlYMYYkkkk......',
    '...kkMYMYlYggYlYMYYMk.....',
    '..kYlYYgMMYggYMMgMYYyk....',
    '.kMYYMYgMYMMgMMMgyMMGk....',
    '.kgMMGMgGGGGgGGGgGGGgk....',
    '.kkkkkkkkkkkkkkkkkkkkk....',
    'kkYYYYYygMYYYyggYYYYyyk...',
    'kgGGGGGggggggGGGGGGGggk...',
    '.kgMMyygGMMGyygGGMMGgk....',
    '.kyyMMyggyyMMGgGyyMygk....',
    '.kMGGGGggGGGGGgggggggk....',
    '.kgMMMyggMMyyygGMMMygk....',
    '.kygMyMggMgMMygggyyygk....',
    '.kgGGGGggGGGGGggGGGggk....',
    '.kGyMMYggMMYYyggMMMygk....',
    '.kggGGGggGGGggggGGGggk....',
    '..kkkkkkkkkkkkkkkkkkk.....',
    '..krrrrrrrrrrrrrrrrrk.....',
    '..kYgYgYgYgYgYgYgYgYk.....',
    '..kkkkkkkkkkkkkkkkkkk.....',
  ])
  return finish()
}
export function caravan() {
  person('drover', { color: 'indigo', hat: 'straw', left: true })
  grid('mule', ink, frames(8, mule), [0.5, 2 / 46])
  const reins = frames(8, (t) => {
    const p = paper(32, 13)
    const y = 9 + Math.sin(t)
    p.line(2, 3, 15, y, 'g')
    p.line(15, y, 30, 2, 'g')
    return p.finish()
  })
  grid('rein', ink, reins)
  const bones = [
    bone('path'),
    bone('guide', 'drover', 0, 0, 0, 0, 2.02),
    bone('load', 'mule', 98, 0, 0.16, 0, 2.12),
    bone('rein', 'rein', 25, -31, -0.1, 0, 1.88),
  ]
  const path = [
    [0, 958, 864],
    [0.2, 765, 725],
    [0.37, 595, 659],
    [0.53, 427, 684],
    [0.72, 280, 749],
    [0.92, 161, 894],
    [0.997, 115, 945],
  ].map(([t, x, y]) => move(t, x - 500, y - 683, (683 - y) * 0.036))
  path.push({ ...path[0], t: 1, easing: 'StepHold' })
  journey(
    'caravan',
    'pack_train',
    [500, 683, 8 - 683 * 0.036],
    bones,
    20000,
    [
      track('path', path),
      track(
        'guide',
        cycle(8 * 19, (i) => i % 8),
      ),
      track(
        'load',
        cycle(8 * 16, (i) => i % 8),
      ),
      track(
        'rein',
        cycle(8 * 16, (i) => i % 8),
      ),
    ],
    'delivery',
    8450,
  )
}
