import { compareRows, index } from './rows.mjs';

// Sum overlap lengths for *all* integer offsets. A translated interval
// [l+d,r+d) enters [a,b) at a-r, then the slope changes at three more
// endpoint differences. This costs one scan of the spans and canvas width.
function overlaps(plane, stencil, canvas) {
  const [width] = canvas;
  const events = new Float64Array(2 * width + 1);
  let pixels = 0;
  for (const [y, spans] of index(plane.rows, canvas, 'spans')) {
    if (!spans.length) continue;
    const mask = stencil.get(y);
    if (!mask) throw Error('Missing a mask row over occupied ink');
    if (mask.length > 1) throw Error('Mask slide needs at most one mask interval per occupied row');
    for (const [l, r] of spans) {
      pixels += r - l;
      if (!mask.length) continue;
      const [[a, b]] = mask;
      events[width + a - r]++;
      events[width + a - l]--;
      events[width + b - r]--;
      events[width + b - l]++;
    }
  }
  if (pixels !== plane.nonzero_pixels) throw Error('Measure every occupied drawing row');
  let slope = 0, value = 0;
  for (let i = 0; i < events.length; i++) {
    value += slope;
    slope += events[i];
    events[i] = value;
  }
  return events;
}

// Slide one unchanged drawing against an edited direct stencil. Results are
// choices for a new trial on the ORIGINAL revision, never edits to the draft.
export function maskSlide({ kind, rep, part, tile, range, ...extra }, before, trial, after, mask) {
  compareRows(before, trial, after);
  const a = before.evidence, b = after.evidence, m = mask?.evidence;
  if (kind !== 'mask_slide' || Object.keys(extra).length || rep !== a.rep || part !== a.part ||
      typeof tile !== 'string' || !tile.trim() || tile === a.tile ||
      !Array.isArray(range) || range.length !== 2 || !range.every(Number.isSafeInteger) || range[0] > range[1])
    throw Error('Name the layer, a new tile and allowed horizontal pixel range [low, high]');
  if (!a.mask || !a.masked?.nonzero_pixels || a.tile !== b.tile || a.mask.tile === b.mask.tile ||
      !m || mask.entity_id !== after.entity_id || mask.revision !== after.revision || mask.draft !== after.draft ||
      m.part !== b.mask.part || m.tile !== b.mask.tile || m.rep !== rep || !m.mask_consumers?.includes(part) ||
      m.basis !== a.basis || m.units !== a.units || !a.canvas.every((v, i) => m.canvas?.[i] === v))
    throw Error('Use an unchanged clipped drawing and its edited direct mask from the same draft');
  const [width, height] = a.canvas;
  if (width > 65535 || height > 65535) throw Error('Invalid drawing canvas');
  const [x, , w] = a.source.bounds ?? [];
  if (!Number.isSafeInteger(x) || !Number.isSafeInteger(w) || x < 0 || w < 1 || x + w > width)
    throw Error('Invalid drawing bounds');
  const low = Math.max(range[0], 0 - x), high = Math.min(range[1], width - x - w);
  if (low > high) throw Error('No offset keeps the ink within the canvas');
  const stencil = index(m.source.rows, a.canvas, 'spans');
  const visible = overlaps(a.masked, stencil, a.canvas);
  const all = overlaps(a.source, stencil, a.canvas);
  if (all[width] !== b.masked.nonzero_pixels) throw Error('Recheck the draft mask and row registration');
  const score = dx => ({ dx, lost: a.masked.nonzero_pixels - visible[width + dx],
    revealed: all[width + dx] - visible[width + dx] });
  // Prefer less change in the other direction, then the smallest motion.
  const better = (p, q) => !q || p.lost + p.revealed < q.lost + q.revealed ||
    (p.lost + p.revealed === q.lost + q.revealed && Math.abs(p.dx) < Math.abs(q.dx));
  let hidden = null, shown = null;
  for (let dx = low; dx <= high; dx++) {
    const row = score(dx);
    if (row.revealed === 0 && better(row, hidden)) hidden = row;
    if (row.lost === 0 && better(row, shown)) shown = row;
  }
  function proposal(choice) {
    if (!choice?.dx) return choice;
    const target = { kind: 'drawing', rep, part, expected_tile: a.tile, tile, origin: [0, 0] };
    const stations = [0, height].map(at => ({ id: 'row_' + at, at, shift: [choice.dx, 0] }));
    return { ...choice, task: { kind: 'form', input: { target, stations } } };
  }
  return { base_revision: before.revision, part, rep, unchanged: score(0),
    keep_hidden: proposal(hidden), keep_visible: proposal(shown) };
}
