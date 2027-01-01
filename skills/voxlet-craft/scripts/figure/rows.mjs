// Compare support at the same canvas coordinates. A change in interval count
// merits inspection. It alone cannot identify a hole or a particular stroke.
export function checkIntervals(spans, y, width) {
  if (!Array.isArray(spans) || spans.some((s, i) =>
    !Array.isArray(s) || s.length !== 2 || !s.every(Number.isSafeInteger) ||
    s[0] < 0 || s[0] >= s[1] || s[1] > width || (i && spans[i - 1][1] >= s[0])))
    throw Error(`Row ${y} needs ordered, disjoint ink intervals`);
}

export function index(rows, [width, height], field) {
  if (!Array.isArray(rows) || !rows.length) throw Error('Measure the same nonempty row selection twice');
  const byY = new Map();
  for (const { y, [field]: spans } of rows) {
    if (!Number.isSafeInteger(y) || y < 0 || y >= height || byY.has(y))
      throw Error('Invalid or repeated profile row');
    checkIntervals(spans, y, width);
    byY.set(y, spans);
  }
  return byY;
}

function comparePlanes(a, b, field) {
  const left = index(a.source.rows, a.canvas, field), right = index(b.source.rows, b.canvas, field);
  const report = { source: differences(left, right) };
  if (a.mask) {
    const maskA = index(a.masked?.rows, a.canvas, field), maskB = index(b.masked?.rows, b.canvas, field);
    if (maskA.size !== left.size || [...left.keys()].some(y => !maskA.has(y)))
      throw Error('Mask and drawing rows differ');
    report.masked = differences(maskA, maskB);
  }
  return report;
}

function differences(a, b) {
  const changes = [];
  let moved = 0;
  if (a.size !== b.size) throw Error('Different row selections');
  for (const [y, spans] of a) {
    const other = b.get(y);
    if (other === undefined) throw Error('Different row selections');
    if (spans.length !== other.length) {
      changes.push({ y, before: spans.length, after: other.length });
      moved++;
    } else if (spans.some(([l, r], i) => l !== other[i][0] || r !== other[i][1])) {
      moved++;
    }
  }
  return { sampled_rows: a.size, changed_rows: moved, interval_changes: changes };
}

export function compareRows(before, trial, after) {
  const a = before?.evidence, b = after?.evidence, entry = trial?.entry;
  if (!a || !b || !before.entity_id || before.entity_id !== after.entity_id ||
      !before.revision || !after.revision || before.draft != null ||
      !after.draft || after.draft !== trial?.operation_id || entry?.state !== 'draft' ||
      entry.base_revision !== before.revision || trial.active_revision !== before.revision ||
      entry.candidate_revision !== after.revision)
    throw Error('Compare an active profile to the named draft from the same trial and revision');
  // An unedited layer can still change after clipping. Bind each edited tile
  // independently, including the case where only the stencil changed.
  function binding(from, to) {
    if (!from) return;
    const edit = trial.shape_summary?.find(({ kind, source: s }) => kind === 'form' &&
      s?.kind === 'drawing' && s.rep === a.rep && s.part === from.part)?.source;
    if (!from.tile || !to?.tile || (edit ? edit.expected_tile !== from.tile || edit.tile !== to.tile
      : from.tile !== to.tile)) throw Error('Unexpected drawing or mask tile');
    return edit;
  }
  const source = binding(a, b), stencil = binding(a.mask, b.mask);
  if ((!source && !stencil) || (stencil && !stencil.mask_consumers?.includes(a.part)) ||
      (source && (source.mask ?? undefined) !== a.mask?.part) ||
      a.rep !== b.rep || a.part !== b.part || a.mask?.part !== b.mask?.part ||
      a.row_alpha_min !== b.row_alpha_min ||
      a.basis !== 'rest_source_alpha' || b.basis !== a.basis ||
      a.units !== 'canvas_px' || b.units !== a.units ||
      !Array.isArray(a.canvas) || a.canvas.length !== 2 || b.canvas?.length !== 2 ||
      !a.canvas.every((n, i) => Number.isSafeInteger(n) && n > 0 && n === b.canvas[i]))
    throw Error('Use the matching rest drawing, mask and canvas');
  const result = { part: a.part, rep: a.rep, sampling: source?.sampling,
    mask_sampling: stencil?.sampling, ...comparePlanes(a, b, 'spans') };
  if (a.row_alpha_min !== undefined)
    result.at_min = { row_alpha_min: a.row_alpha_min, ...comparePlanes(a, b, 'spans_at_min') };
  return result;
}
