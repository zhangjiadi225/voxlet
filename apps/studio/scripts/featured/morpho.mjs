import { createHash } from 'node:crypto';

// Stratify by image area, then bias each sample towards the brightest fibre
// in that cell. A dimmer population describes the transparent membrane.
// All three poses share point IDs, so the host can scrub in either direction.
export function morpho(base, { data, width, height }) {
  const source = structuredClone(base);
  const surface = source.representations.solid;
  const round = n => Math.round(n * 10000) / 10000;
  const tau = Math.PI * 2;
  const rand = n => {
    const v = Math.sin(n * 61.39) * 9253.81;
    return v - Math.floor(v);
  };
  const revision = createHash('sha256').update(data).digest('hex').slice(0, 16);
  const stride = 3;
  for (const side of ['west', 'east']) {
    const points = {};
    const node = surface.nodes[side];
    node.patches = { silk: { center: [0, 0, 0], material: { rgb: [255, 255, 255] },
      shape: { kind: 'points', points } } };
    const { deltas: wave } = surface.morph_targets[side + '_wave'] = { part: side, base_geometry_revision: revision, deltas: [] };
    const { deltas: spiral } = surface.morph_targets[side + '_wings'] = { part: side, base_geometry_revision: revision, deltas: [] };

    const left = side === 'west' ? 0 : width / 2;
    const right = left + width / 2;
    for (let y = 0; y < height; y += stride) for (let x = left; x < right; x += stride) {
      let best = 0, pixel = 0;
      for (let j = y; j < Math.min(y + stride, height); j++) for (let i = x; i < Math.min(x + stride, right); i++) {
        const k = (j * width + i) * 4;
        const l = Math.max(data[k], data[k + 1], data[k + 2]) * (.73 + .27 * rand(k));
        if (l > best) { best = l; pixel = k; }
      }
      if (best < 23 + 38 * rand(pixel + 1)) continue;
      const u = (pixel / 4 % width - width / 2) / width;
      const v = (.478 * height - Math.floor(pixel / 4 / width)) / width;
      const grain = rand(pixel + 3), edge = Math.min(1, best / 212);
      const scale = 33;
      const pos = [u * scale, Math.abs(u) * (.45 + 1.8 * Math.sin(v * 14)) + (grain - .5) * .25,
        v * scale * 1.08].map(round);
      const rgb = Array.from(data.subarray(pixel, pixel + 3), c => Math.min(255, Math.round(c * (.61 + edge * .2))));
      const radius = round(.021 + edge * .009 + grain ** 7 * .027);
      const point_id = 's' + spiral.length;
      points[point_id] = { pos, normal: [0,-1,0], radius, material: { rgb, emissive: round(.04 + edge * .22), roughness: .58 } };
      const address = { kind: 'named', patch: 'silk', point_id };
      const delta = p => p.map((a, i) => round(a - pos[i]));
      const r = Math.sqrt(rand(pixel + 6)) * 12.8;
      const a = (pixel % 12) / 12 * tau + r * .39 + .35 * grain;
      const xw = u * 34 + grain * .5, z = Math.sin(xw * .31 + v * 5) * 4.2;
      wave.push({ address, pos_delta: delta([xw, v * 9, z + v * 7 + grain]) });
      spiral.push({ address, pos_delta: delta([r * Math.cos(a), v * 13, r * Math.sin(a) * .72]) });
    }
  }
  // The bind surface is the finished butterfly, including in an inspector.
  // Invert the original weights so pulse=0 is the spiral and pulse=1 is rest.
  source.params.pulse.default_value = 1;
  for (const [key, driver] of Object.entries(source.drivers)) {
    if (!key.endsWith('_wings')) continue;
    driver.samples = [0,.5,1].map(input => ({ input, value: { kind: 'scalar', value: input === 0 ? 1 : 0 } }));
  }
  const west = [-9,-13,-31,-48,-37,-19,-7,-5,-9];
  source.actions.flight = { beats_ms: [0,220,390,510,620,820,1040,1390,1640],
    angles_deg: { west, east: west.map(v => -v) }, looped: true };
  // A fixed wing spread keeps the projected disc steady during the eclipse.
  const lunar = [-12,-32,-51,-23,-6,-6,-38,-5,-48,-8,-17,-12];
  source.actions.lunar = { beats_ms: [0,430,660,950,1440,6340,6750,7080,7550,8050,8550,9000],
    angles_deg: { west: lunar, east: lunar.map(v => -v) }, looped: false };
  return source;
}
