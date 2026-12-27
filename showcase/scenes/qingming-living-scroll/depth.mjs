// Authored outlines in plate pixel coordinates. voxlet dissect-layers reads the
// two depth classes and extracts the *original* colors (including the timber).
import { crc32, deflateSync } from 'node:zlib'
import { writeFileSync } from 'node:fs'
import { regions, readPixels, scan, water, width as W, height as H } from './regions.mjs'

const [layer, input, output] = process.argv.slice(2)
const rail = [
  [870, 416],
  [884, 360],
  [913, 300],
  [948, 245],
  [989, 199],
  [1030, 161],
  [1075, 132],
  [1120, 110],
  [1170, 95],
  [1225, 86],
  [1270, 87],
  [1322, 95],
  [1370, 110],
  [1414, 127],
  [1460, 151],
  [1503, 178],
]
const arch = [
  [1503, 231],
  [1473, 238],
  [1390, 229],
  [1360, 205],
  [1308, 178],
  [1261, 167],
  [1210, 172],
  [1160, 187],
  [1115, 209],
  [1078, 234],
  [1040, 269],
  [993, 325],
  [962, 381],
  [937, 442],
  [913, 529],
]
const layers = {
  // The boat enters the arch, disappears behind the bridge approach and
  // emerges through the lane between the left wharf and the foreground pier.
  quay: [
    [
      [315, 590],
      [315, 384],
      [352, 364],
      [455, 359],
      [496, 328],
      [628, 329],
      [629, 275],
      [680, 215],
      [744, 205],
      [741, 194],
      [769, 169],
      [747, 141],
      [750, 0],
      [1953, 0],
      [1953, 212],
      [1503, 211],
      ...arch,
      [947, 528],
      [964, 481],
      [1005, 470],
      [1158, 469],
      [1226, 526],
      [1350, 539],
      [1380, 508],
      [1524, 513],
      [1650, 518],
      [1780, 558],
      [1953, 492],
      [1953, 590],
    ],
  ],
  near: [
    [...rail, ...arch, [882, 510]],
    [
      [787, 438],
      [799, 425],
      [843, 416],
      [895, 417],
      [935, 442],
      [921, 459],
      [877, 467],
      [809, 458],
    ],
    [
      [682, 676],
      [716, 648],
      [820, 644],
      [860, 630],
      [1010, 562],
      [1038, 549],
      [1170, 655],
      [1390, 591],
      [1953, 612],
      [1953, 805],
      [720, 805],
      [817, 678],
    ],
    [
      [0, 582],
      [128, 512],
      [206, 530],
      [277, 582],
      [271, 599],
      [183, 602],
      [175, 730],
      [110, 805],
      [0, 805],
    ],
    [
      [500, 436],
      [556, 412],
      [594, 413],
      [634, 436],
      [627, 454],
      [563, 460],
    ],
    [
      [959, 528],
      [983, 475],
      [1154, 472],
      [1191, 508],
      [1257, 528],
      [1298, 545],
      [1083, 552],
      [957, 535],
    ],
    [
      [306, 499],
      [338, 435],
      [482, 424],
      [535, 446],
      [558, 461],
      [515, 505],
      [404, 491],
    ],
  ],
}

// Scanline depth map for the CLI sidecar protocol, no extra image libraries.
const pixels = Buffer.alloc((W + 1) * H)
for (const polygon of layers[layer] ?? []) {
  scan(polygon, (y, x0, x1) => {
    const base = y * (W + 1) + 1
    pixels.fill(255, base + x0, base + x1)
  })
}
if (!layers[layer]) {
  const { sections, labels } = regions(input)
  const index = sections.findIndex((x) => x.id === layer)
  if (index < 0) throw Error('No depth stencil for ' + layer)
  for (let i = 0; i < labels.length; i++) {
    if (labels[i] === index) pixels[i + Math.floor(i / W) + 1] = 255
  }
}
if (layer === 'quay') {
  // Sample only the shoreline fringes. Distinguish the muted green water
  // visible *between* the wharf poles and leaves from solid foreground.
  const rgb = readPixels(input)
  for (const [x0, y0, x1, y1] of [
    [0, 203, 208, 506],
    [208, 300, 364, 480],
    [334, 319, 629, 395],
    [1530, 265, W, 515],
    [926, 309, 1100, 470],
  ]) {
    for (let y = y0; y < y1; y++)
      for (let x = x0; x < x1; x++) {
        pixels[y * (W + 1) + x + 1] = water(rgb, y * W + x) ? 0 : 255
      }
  }
}
if (pixels.reduce((n, v) => n + (v === 255), 0) >= (W * H) / 2)
  throw Error('Foreground must occupy less than half the depth map')
function u32(n) {
  const b = Buffer.alloc(4)
  b.writeUInt32BE(n)
  return b
}
function chunk(name, data) {
  const body = Buffer.concat([Buffer.from(name), data])
  return Buffer.concat([u32(data.length), body, u32(crc32(body))])
}
writeFileSync(
  output,
  Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    chunk('IHDR', Buffer.concat([u32(W), u32(H), Buffer.from([8, 0, 0, 0, 0])])),
    chunk('IDAT', deflateSync(pixels)),
    chunk('IEND', Buffer.alloc(0)),
  ]),
)
