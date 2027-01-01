import { writeFileSync } from 'node:fs';
import { rgbaPng } from '../rgba-png.mjs';

export function extent(points) {
  const low = [Infinity, Infinity, Infinity], high = low.map(x => -x);
  for (const { pos } of points) for (let k = 0; k < 3; k++) {
    low[k] = Math.min(low[k], pos[k]);
    high[k] = Math.max(high[k], pos[k]);
  }
  if (!points.length || !low.concat(high).every(Number.isFinite)) throw Error('Empty or invalid surface');
  const [width, depth, height] = high.map((x, i) => x - low[i]);
  return { high: high[2], low: low[2], height, width, depth, center_x: (high[0] + low[0]) / 2,
    center_y: (high[1] + low[1]) / 2, count: points.length };
}

// A lightweight orthographic observation for an external vision model. This
// uses the imported RGB samples and a depth buffer, not the GPU's PBR shader.
// Coordinates are continuous with the origin at the top left pixel corner.
export function front(path, points, box, size = 448) {
  const radius = points.reduce((r, p) => Math.max(r, p.radius), 0);
  const scale = (size - 32) / (Math.max(box.height, box.width) + 2 * radius);
  const center = size / 2, mid = (box.high + box.low) / 2;
  const rgba = Buffer.alloc(size * size * 4), z = new Float32Array(size * size).fill(Infinity);
  let left = size, top = size, right = 0, bottom = 0;
  for (const { pos, radius, material, normal } of points) {
    const u = center + (pos[0] - box.center_x) * scale, v = center + (mid - pos[2]) * scale;
    const r = Math.max(1, radius * scale);
    const light = 0.74 + 0.32 * Math.max(0, normal[2] * 0.57 - normal[1] * 0.79 - normal[0] * 0.21);
    for (let y = Math.max(0, Math.floor(v - r)); y <= Math.min(size - 1, v + r); y++) {
      for (let x = Math.max(0, Math.floor(u - r)); x <= Math.min(size - 1, u + r); x++) {
        const i = y * size + x;
        if ((x + 0.5 - u) ** 2 + (y + 0.5 - v) ** 2 > r * r || z[i] <= pos[1]) continue;
        z[i] = pos[1];
        for (let k = 0; k < 3; k++) rgba[4 * i + k] = Math.min(255, Math.round(material.rgb[k] * light));
        rgba[4 * i + 3] = 255;
        left = Math.min(left, x);
        top = Math.min(top, y);
        right = Math.max(right, x + 1);
        bottom = Math.max(bottom, y + 1);
      }
    }
  }
  writeFileSync(path, rgbaPng(size, size, rgba), { flag: 'wx' });
  return { width: size, height: size, scale, center_px: center, top_px: center - box.height * scale / 2,
    bottom_px: center + box.height * scale / 2, alpha_bounds: { left, top, right, bottom },
    bounds: 'half-open pixels', view: 'orthographic from -Y, Z up, imported sample RGB' };
}
