import { grid } from './stage.mjs'
import { paper, ink, frames } from './pixels.mjs'

const robes = {
  indigo: ['27374b', '42638a', '6d94aa'],
  celadon: ['334b49', '57817a', '8aa997'],
  cream: ['9e7657', 'edd1a2', 'fff0cd'],
  mist: ['515764', '808d9d', 'b2bec3'],
  rust: ['79372b', 'b05332', 'd27a45'],
  ochre: ['845037', 'be773f', 'efa757'],
  plum: ['593944', '8f4d54', 'ba7070'],
  tea: ['543a33', '926045', 'bb8357'],
  moss: ['454334', '797342', 'b7a063'],
  ink: ['282835', '3d4055', '626881'],
}
const heads = {
  profile: ['.kkkkk.', 'kHHhhhk', 'khhhffk', 'khfffFk', 'kfbffhk', '.kbfffk', '..kbffk', '..kbbk.'],
  back: ['.kkkkk.', 'kHHhhhk', 'khhhhhk', 'khhhhhk', 'khhhhfK', '.khhhbk', '..kbbk.', '..kffk.'],
  front: ['.kkkkk.', 'khHHhhk', 'khhffhk', 'kfffffk', 'kbhffhk', '.kffFfk', '.kbffk.', '..kbk..'],
}
const hats = {
  bun: ['.....kkk...', '....khHhk..', '.....khk...', '....kkkkk..'],
  cap: ['...kkkkk...', '..kHHHhhk..', '..khhhhhhkk', 'kkhhhhhhhk.'],
  straw: ['.....kk....', '...kMYYMk..', '..kYMYYyGk.', 'kyMYYYyGGGk', 'kkkkgggggkk'],
  scarf: ['...........', '..kllwlkk..', '.kpPPllPlk.', 'kPkkpppppk.'],
  knots: ['..kk...kk..', '.kHhk.khhk.', '..krkhhrk..', '...khhhhk..'],
}
export function person(
  id,
  { color, hat = 'bun', action = 'walk', view = 'profile', left = false, robe = false, load = false },
) {
  const [a, c, u] = robes[color]
  const palette = { ...ink, a, c, u }
  const walking = action === 'walk',
    ship = ['pole', 'haul', 'signal'].includes(action)
  const drawings = frames(8, (phase, i) => {
    const width = load ? 48 : 36
    const { line, dot, stamp, finish } = paper(width, 46)
    const swing = Math.sin(phase),
      reach = (1 - Math.cos(phase)) / 2
    const stride = walking ? Math.round(swing * 5) : 0
    const dip = walking ? Math.round(Math.abs(swing) * 1.5) : Math.round(reach)
    const lean =
      { pole: 3 + reach * 3, haul: 2 - reach * 4, trade: reach * 3, lean: 2 + reach * 3, walk: 1 }[action] ?? 0
    const x = width / 2,
      waist = 30 + dip + (action === 'pole' ? 2 : 0)
    const X = Math.round(x + lean),
      shoulder = waist - 9 + Math.round(Math.abs(lean) * 0.35)
    const wide = ship ? 5 : 2
    if (!ship && !['lean', 'watch'].includes(action)) {
      line(x - 9, 44, x + 4, 44, 'z')
      line(x - 6, 43, x + 3, 43, 'P')
    }
    // Alternating planted and lifted feet. Sleeves swing opposite the near foot.
    for (const side of [-1, 1]) {
      const lift = walking ? Math.round(Math.max(0, side * Math.cos(phase)) * 3) : 0
      const fx = x + side * (wide + stride),
        fy = 43 - lift
      const knee = x + side * wide * 0.6 + side * stride * 0.45 + lift + (ship ? 2 : 0)
      const kneeY = fy - 5
      const cloth = side === 1 ? 'P' : 'p'
      line(x + side, waist, knee, kneeY, 'k', 3)
      line(knee, kneeY, fx, fy - 1, 'k', 2)
      line(x + side, waist, knee, kneeY, cloth, 2)
      line(knee, kneeY, fx, fy - 1, cloth, 1)
      line(knee + 1, kneeY, fx + 1, fy - 2, side === 1 ? 'l' : 'P')
      line(fx, fy, fx + 2, fy, 'h', 1)
      dot(fx + 2, fy - 1, 'i')
    }
    function arm(sx, sy, ex, ey, hx, hy, near) {
      line(sx, sy, ex, ey, 'k', 3)
      line(ex, ey, hx, hy, 'k', 2)
      line(sx, sy, ex, ey, near ? 'c' : 'a', 2)
      line(ex, ey, hx, hy, near ? 'c' : 'a', 1)
      line(ex - 1, ey - 1, hx - 1, hy - 1, near ? 'u' : 'c')
      line(hx, hy, hx + 1, hy, 'K', 1)
      line(hx, hy - 1, hx + 1, hy - 1, 'F')
      dot(hx + 1, hy, 'f')
    }
    const sy = shoulder
    let far = [X + 3, sy + 5, X + 4 + stride, sy + 10, true]
    let near = [x - 4 - stride * 0.7, sy + 6, x - 3 - stride, sy + 10, true]
    switch (action) {
      case 'trade':
        far = [X + 6, sy + 4, X + 9, sy + 3, false]
        near = [X - 1, sy + 6, X + 3 + reach * 5, sy + 6 - reach * 4, true]
        break
      case 'watch':
        near = [X - 5, sy + 5, X + 1, sy + 8, true]
        break
      case 'lean':
        far = [X + 5, sy + 4, X + 8, sy + 7, false]
        near = [X - 2, sy + 6, X + 4, sy + 7 + reach * 3, true]
        break
      case 'signal':
        near = [X + 3, sy - 3 - reach, X + 8, sy - 4 - 7 * reach, true]
        break
      case 'haul':
        far = [X + 6, sy + 2, X + 9, sy + 3, false]
        near = [X + 2, sy + 4, X + 8, sy + 4, true]
        break
      case 'pole':
        far = [X + 4, sy - 2, X + 5, sy - 4, false]
        near = [X + 1, sy + 4, X + 3, sy + 5, true]
        break
    }
    arm(X + 3, sy, ...far)
    // Cross-collared tunic, sash and a flared hem.
    const hem = robe ? 40 : waist + 4
    for (let y = sy - 1; y <= hem; y++) {
      const mid = Math.round(x + lean * Math.max(0, (waist - y) / 9))
      const half = y === sy - 1 ? 3 : y < waist ? 4 : 5 + Math.floor((y - waist) / 4)
      const low = y === hem
      line(mid - half, y, mid + half, y, 'k')
      if (low) continue
      line(mid - half + 1, y, mid + half - 1, y, 'a')
      line(mid - half + 3, y, mid + half - 1, y, 'c')
      dot(mid + half - 1, y, 'u')
      if (y > waist + 1) dot(mid - 1, y, 'a')
    }
    line(x - 4, waist - 2, x + 4, waist - 2, 'k')
    line(x - 4, waist - 1, x + 4, waist - 1, 'g')
    if (view !== 'back') {
      line(X - 2, sy - 1, X + 2, sy + 4, 'w')
      line(X + 3, sy - 1, X + 1, sy + 6, 'a')
    } else line(X - 3, sy, X + 2, sy + 1, 'u')
    stamp(X - 3, sy - 8, heads[view])
    stamp(X - 5, sy - 11, hats[hat])
    if (hat === 'scarf') line(X - 3, sy - 8, X - 6, sy - 3, 'l')
    if (load) {
      // Shoulder pole. Both baskets hang vertically during the stride.
      const top = sy + 1
      line(X - 16, top, X + 16, top + dip, 'K', 1)
      line(X - 16, top - 1, X + 16, top + dip - 1, 'M')
      for (const sign of [-1, 1]) {
        const bx = X + sign * 15,
          by = top + 9 + sign * Math.round(swing)
        line(bx, top + 1, bx - 4, by, 'g')
        line(bx, top + 1, bx + 4, by, 'g')
        stamp(bx - 5, by - 2, [
          '...otoo....',
          '.ktYttYyok.',
          'kYYYYyyGyGk',
          'kgggggggggk',
          '.kMyMMMyGk.',
          '.kgyGGygGk.',
          '.kMyMMyyGk.',
          '..kGGGGgk..',
          '...kkkkk...',
        ])
      }
      near = [X - 2, sy + 6, X + 4, top + 1, true]
    }
    arm(X - 3, sy + 1, ...near)
    return finish(left)
  })
  grid(id, palette, drawings, [0.5, 2 / 46])
}
