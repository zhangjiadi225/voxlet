// L0 drawings for voxlet craft-pixel. The pen stamps hard-edged pixels,
// leaving both the palette and every discrete pose editable in the recipe.
export const ink = {
  k: '302329',
  K: '50383a',
  h: '26232a',
  H: '41414c',
  i: '625551',
  z: 'b78054',
  f: 'f2b278',
  F: 'ffe0a1',
  b: 'b56643',
  p: '715749',
  P: 'b39571',
  l: 'ead4ab',
  w: 'fff2cd',
  g: '74432d',
  G: 'ac673b',
  y: 'd8954b',
  Y: 'ffce73',
  r: 'b4482b',
  o: 'e07034',
  t: '777744',
  s: '685245',
  m: 'ae7951',
  M: 'd6a968',
  W: 'f5e8b2',
  v: '8b8b69',
  V: 'c2ba8b',
}
export const frames = (n, fn) => Array.from({ length: n }, (_, i) => fn((2 * Math.PI * i) / n, i))
export function paper(width, height) {
  const rows = Array.from({ length: height }, () => Array(width).fill('.'))
  function dot(x, y, c) {
    x = Math.round(x)
    y = Math.round(y)
    if (rows[y] && x >= 0 && x < width) rows[y][x] = c
  }
  function line(ax, ay, bx, by, c, r = 0) {
    const n = Math.ceil(Math.max(Math.abs(bx - ax), Math.abs(by - ay))) || 1
    for (let i = 0; i <= n; i++) {
      for (let v = -r; v <= r; v++)
        for (let u = -r; u <= r; u++) {
          if (u * u + v * v <= r * r + 0.5 * r)
            dot(ax + ((bx - ax) * i) / n + u, ay + ((by - ay) * i) / n + v, c)
        }
    }
  }
  function stamp(x, y, pattern) {
    pattern.forEach((row, j) =>
      [...row].forEach((c, i) => {
        if (c !== '.') dot(x + i, y + j, c)
      }),
    )
  }
  function finish(flip = false) {
    return rows.map((row) => (flip ? row.reverse() : row).join(''))
  }
  return { dot, line, stamp, finish }
}
