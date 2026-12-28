import type { VoxletEntitySource } from '@voxlet/web';

/** Each study has one optional edit. Only the source branches touched by the
 * edit are copied. The imported originals also supply the asset library. */
export type StudyVariation = {
  label: readonly [string, string];
  detail: readonly [string, string];
  frameMs: number;
  apply: (source: VoxletEntitySource) => VoxletEntitySource;
};

export const jadeSilk: StudyVariation = {
  label: ['Jade ribbons', '换青碧绸带'],
  detail: ['Only the red silk changes. Keep the gold trim, face and timing.',
    '只换红绸，保留金边、面容和原有动作。'],
  frameMs: 1200,
  apply(source) {
    const front = source.representations.front;
    if (front?.kind !== 'pixels' || front.live) throw Error('Missing courier layers');
    // Two-character keys are shared with the jacket. Reserve six new shades
    // within the indexed palette and replace whole tokens on all drawings.
    const silk: Record<string, string> = {
      '0g': 's0', '0v': 's1', '0w': 's1', '08': 's2', '6l': 's2',
      '40': 's3', '1v': 's3', '33': 's4', '2e': 's4', '56': 's5',
    };
    const jade = { s0: '#0c3342', s1: '#0b4951', s2: '#076061', s3: '#00817a', s4: '#18aaa0', s5: '#57d9bd' };
    if (Object.keys(jade).some(key => Object.hasOwn(front.palette, key))) throw Error('Silk palette collision');
    const ribbon = front.layers.find(layer => layer.part === 'streamers');
    if (!ribbon) throw Error('Missing ribbons');
    const frames = ribbon.frames.map(frame => {
      const recolored = frame.map(row => row.replace(/../g, key => silk[key] ?? key));
      if (recolored.every((row, i) => row === frame[i])) throw Error('Missing red ribbon drawing');
      return recolored;
    });
    const layers = front.layers.map(layer => layer === ribbon ? { ...layer, frames } : layer);
    return { ...source, representations: { ...source.representations,
      front: { ...front, palette: { ...front.palette, ...jade }, layers } } };
  },
};

export const fourthStorey: StudyVariation = {
  label: ['Add a storey', '塔楼加一层'],
  detail: ['Extend the tower above its third roof. Keep the bridge and the traveller.',
    '沿三层屋脊向上加盖，保留桥面和行人的路线。'],
  frameMs: 4000,
  apply(source) {
    const solid = source.representations.solid;
    if (solid?.kind !== 'surface') throw Error('Missing island');
    const tower = solid.nodes.bell_tower;
    const original = tower?.patches;
    if (!original?.deck_140?.center || !original.ridge_139?.center || !original.ridge_209?.center)
      throw Error('Missing bell tower decks');
    // The third storey runs from deck_140 to ridge_209. Match its overlap
    // with the previous roof, then lift the existing spire by the new rise.
    const patches = { ...original };
    const deck = original.deck_140.center[2];
    const ridge = original.ridge_209.center[2];
    const nextDeck = deck + ridge - original.ridge_139.center[2];
    const taper = 0.8;
    const rise = nextDeck + (ridge - deck) * taper - ridge;
    for (const [key, patch] of Object.entries(original)) {
      const [x, y, z] = patch.center ?? [0, 0, 0];
      if (key === 'spire' || /^finial(_\d+)?$/.test(key)) {
        patches[key] = { ...patch, center: [x, y, z + rise] };
        continue;
      }
      const index = Number(key.split('_').at(-1));
      if (!(index >= 140 && index <= 209)) continue;
      if (patch.shape.kind !== 'box' || patches['loft_' + key]) throw Error('Unexpected tower structure');
      const [w, d, h] = patch.shape.size;
      patches['loft_' + key] = { ...patch,
        center: [x * taper, y * taper, nextDeck + (z - deck) * taper],
        shape: { kind: 'box', size: [w * taper, d * taper, h * taper] } };
    }
    const nodes = { ...solid.nodes, bell_tower: { ...tower, patches } };
    return { ...source, representations: { ...source.representations, solid: { ...solid, nodes } } };
  },
};

export const glide: StudyVariation = {
  label: ['Glide', '展翅滑翔'],
  detail: ['Hold the wings open for one beat. Keep every particle and the spiral.',
    '聚形后延长展翅，保留每个粒子和原有旋涡轨迹。'],
  frameMs: 3500,
  apply(source) {
    const idle = source.actions?.idle;
    const wings = idle?.angles_deg;
    if (!idle || !wings?.west || !wings.east) throw Error('Missing wing beats');
    const angles = new Map([[3500, 14], [3790, 4], [4100, 5], [4480, 12]]);
    if ([...angles.keys()].some(ms => !idle.beats_ms.includes(ms))) throw Error('Missing glide interval');
    const wing = (keys: number[], side: number) => keys.map((value, i) => {
      const angle = angles.get(idle.beats_ms[i]);
      return angle === undefined ? value : side * angle;
    });
    const angles_deg = { ...wings, west: wing(wings.west, -1), east: wing(wings.east, 1) };
    return { ...source, actions: { ...source.actions, idle: { ...idle, angles_deg } } };
  },
};
