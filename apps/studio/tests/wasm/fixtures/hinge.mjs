import { rgbaPng } from '../../../../../scripts/authoring/rgba-png.mjs';
export function hinge(withTip = false) {
  // Same one-pixel tile as the CLI live drawing example. Both actors share this rig.
  const png = rgbaPng(1, 1, [30, 60, 90, 255]).toString('base64');
  const base = {
    schema_version: 5, entity_id: 'hinge', parts: { bar: { role: 'joint' } },
    actions: { swing: { beats_ms: [0, 150, 300], tracks: {
      bar: { kind: 'angle', keys: [{ ms: 0, deg: 0 }, { ms: 75, deg: 45 }, { ms: 300, deg: 0 }] },
    } } },
    representations: { front: { kind: 'pixels', canvas: [8, 8], live: {
      tiles: { a: { png, origin: [3, 3] } },
      layers: [{ part: 'bar', pivot: [3.5, 3.5], frames: ['a'] }],
    } } },
  };
  if (withTip) {
    // A child away from the pivot makes the parent's rotation observable.
    base.parts.tip = { role: 'tip', parent: 'bar' };
    const live = base.representations.front.live;
    live.tiles.b = { png, origin: [6, 3] };
    live.layers.push({ part: 'tip', pivot: [6.5, 3.5], frames: ['a', 'b'] });
  }
  return base;
}
