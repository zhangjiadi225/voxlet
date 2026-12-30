// Source drawings include hidden pixels and held frames. Visible samples alone
// cannot tell whether changing a palette entry will affect a protected part.
function cells(row, width, visit) {
  let result = '';
  for (let i = 0; i < row.length; i += width) result += visit(row.slice(i, i + width));
  return result;
}

function usage(art) {
  const width = Object.keys(art.palette)[0]?.length;
  if (!width || art.live || art.kind !== 'pixels') throw Error('Choose a baked palette representation');
  const owners = new Map();
  const layers = art.layers.map(({ part, frames }) => {
    const counts = new Map();
    for (const rows of frames) for (const row of rows) cells(row, width, key => {
      if (Object.hasOwn(art.palette, key)) {
        if (!owners.has(key)) owners.set(key, new Set());
        owners.get(key).add(part);
        counts.set(key, (counts.get(key) ?? 0) + 1);
      }
      return key;
    });
    return { part, frames: frames.length, counts };
  });
  return { width, owners, layers };
}

export function inventory(art) {
  const { owners, layers } = usage(art);
  return {
    colors: Object.fromEntries(Array.from(owners, ([key, parts]) => [key, [art.palette[key], ...parts]])),
    layers: layers.map(({ part, frames, counts }) => ({ part, frames, cells: Object.fromEntries(counts) })),
  };
}

function rgba(hex) {
  const raw = hex.trim().replace(/^#+/, '');
  if (!/^(?:[\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})$/i.test(raw)) throw Error('Invalid hex color: ' + hex);
  const full = raw.length <= 4 ? [...raw].map(ch => ch + ch).join('') : raw;
  return full.toLowerCase().padEnd(8, 'f');
}

// Allocate only when a shared glyph must continue to mean two different
// colors. Fixed-width keys are ASCII, with all-dot and all-space reserved.
function freeKey(palette, width) {
  const chars = Array.from({ length: 94 }, (_, i) => String.fromCharCode(33 + i));
  const size = Object.keys(palette).length;
  for (let i = 0; i <= size + 1; i++) {
    let key = '', n = i;
    do {
      key = chars[n % chars.length] + key;
      n = Math.floor(n / chars.length);
    } while (n);
    if (key.length > width) break;
    key = key.padStart(width, chars[0]);
    if (!/^\.+$/.test(key) && !Object.hasOwn(palette, key)) return key;
  }
  throw Error('No spare key at this glyph width. Use a drawing edit.');
}

export function recolor(source, rep, colors) {
  const result = structuredClone(source);
  const art = result.representations[rep];
  const { width, owners } = usage(art);
  const changes = [], replacements = new Map(), groups = new Map();
  for (const [part, map] of Object.entries(colors)) {
    if (!Object.hasOwn(source.parts, part) || source.parts[part].locked?.includes('color'))
      throw Error('Unknown or color-locked part: ' + part);
    if (!map || typeof map !== 'object' || Array.isArray(map) || !Object.keys(map).length)
      throw Error('Supply colors by glyph for ' + part);
    replacements.set(part, new Map());
    for (const [key, hex] of Object.entries(map)) {
      const users = owners.get(key);
      if (!users?.has(part)) throw Error('Unused key ' + key + ' in ' + part);
      const before = source.representations[rep].palette[key];
      const from = rgba(before), to = rgba(hex);
      if (from.slice(6) !== to.slice(6) || from.endsWith('00')) throw Error('Preserve visible alpha: ' + key);
      if (from === to) throw Error('Unchanged color: ' + key);
      if (!groups.has(key)) groups.set(key, new Map());
      const choices = groups.get(key);
      if (!choices.has(to)) choices.set(to, { hex, parts: [] });
      choices.get(to).parts.push(part);
    }
  }
  if (!groups.size) throw Error('No colors selected');
  for (const [key, choices] of groups) {
    const before = art.palette[key];
    for (const { hex, parts } of choices.values()) {
      // Only split when some owners still need a different color. Preserve
      // sharing between parts that chose the same shade of the same swatch.
      const target = parts.length === owners.get(key).size ? key : freeKey(art.palette, width);
      if (target !== key) for (const part of parts) replacements.get(part).set(key, target);
      art.palette[target] = hex;
      changes.push({ parts, key, target, before, after: hex });
    }
  }
  for (const layer of art.layers) {
    const swaps = replacements.get(layer.part);
    if (swaps?.size) layer.frames = layer.frames.map(rows =>
      rows.map(row => cells(row, width, key => swaps.get(key) ?? key)));
  }
  return { result, changes };
}
