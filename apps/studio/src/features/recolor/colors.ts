import type { VoxletAuthorEdit, VoxletAuthorResult, VoxletPixelColors } from '@voxlet/web';
import { ProjectProblem } from '../../shared/problem.ts';

type Beat = VoxletPixelColors['beats'][number];
type Swatch = VoxletPixelColors['palette'][number];
export type Scope = 'current' | 'selection' | 'action';

export function hex({ rgba }: Swatch) {
  return '#' + rgba.map(n => n.toString(16).padStart(2, '0')).join('');
}

/** The last beat of a loop is already the first beat of the next cycle.
 * The source editor writes both keys when editing the first one. */
export function sampledBeats(info: VoxletPixelColors) {
  return info.beats.filter(b => b.beat === b.sampled_beat);
}

export function beatAt(info: VoxletPixelColors, time: number) {
  const end = info.beats.at(-1)!;
  const t = end.beat !== end.sampled_beat && end.time_ms > 0 ? time % end.time_ms : time;
  return info.beats.reduce((prev, b) => b.time_ms <= t ? b.sampled_beat : prev, 0);
}

function count(beat: Beat, glyph: string) {
  return Object.hasOwn(beat.hits, glyph) ? beat.hits[glyph] : 0;
}

export function swatches(info: VoxletPixelColors, initialBeat?: number) {
  const glyphs = new Map(info.palette.map(swatch => [swatch.glyph, hex(swatch)]));
  const visible = new Map<string, { atCursor: number; total: number }>();
  for (const beat of sampledBeats(info)) {
    for (const [glyph, hits] of Object.entries(beat.hits)) {
      const color = glyphs.get(glyph);
      if (!color || !hits) continue;
      const row = visible.get(color) ?? { atCursor: 0, total: 0 };
      row.total += hits;
      if (beat.beat === initialBeat) row.atCursor += hits;
      visible.set(color, row);
    }
  }
  return [...visible.entries()].sort(([, a], [, b]) => b.atCursor - a.atCursor || b.total - a.total)
    .map(([color]) => color);
}

export function colorHits(info: VoxletPixelColors, from: string) {
  const matching = info.palette.filter(swatch => hex(swatch) === from);
  return sampledBeats(info).map(beat => {
    const keys = matching.filter(swatch => count(beat, swatch.glyph));
    return { ...beat, keys, pixels: keys.reduce((sum, s) => sum + count(beat, s.glyph), 0) };
  });
}

// Fixed-width ASCII keys. A full one-byte palette must not be silently widened
// because that would reinterpret every row, including unedited artwork.
function availableGlyph(palette: Swatch[]) {
  const used = new Set(palette.map(s => s.glyph));
  const width = palette[0].glyph.length;
  const digits = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz' +
    Array.from({ length: 94 }, (_, i) => String.fromCharCode(i + 33)).filter(c => !/[a-zA-Z0-9]/.test(c)).join('');
  for (let i = 0; i <= used.size + 1; i++) {
    let n = i;
    let glyph = '';
    do {
      glyph = digits[n % digits.length] + glyph;
      n = Math.floor(n / digits.length);
    } while (n > 0);
    if (glyph.length > width) break;
    glyph = glyph.padStart(width, '0');
    if (!used.has(glyph) && !/^\.+$/.test(glyph)) return glyph;
  }
  throw new ProjectProblem('Palette full. Choose an existing color.', '色键已用完，请选用原稿已有的颜色。');
}

export function colorChanges(info: VoxletPixelColors, from: string, rgb: string, selected: number[]) {
  if (info.locked.includes('color')) throw new ProjectProblem('Color locked', '这个部件的颜色已锁定。');
  if (!/^#[\da-f]{6}$/i.test(rgb)) throw new ProjectProblem('Invalid RGB color', '请输入 6 位十六进制颜色。');
  // Preserve source coverage, including for translucent paint and shape locks.
  const to = rgb.toLowerCase() + from.slice(7);
  if (to === from) throw new ProjectProblem('Choose a different color', '请选择另一种颜色。');
  const beats = colorHits(info, from);
  const wanted = new Set(selected);
  const rows = beats.filter(b => wanted.has(b.beat) && b.pixels);
  if (!rows.length || rows.length !== wanted.size)
    throw new ProjectProblem('No visible match in one or more beats.', '所选拍点中有未命中原色的画面，请重新选择。');
  const existing = info.palette.find(s => hex(s) === to);
  const glyph = existing?.glyph ?? availableGlyph(info.palette);
  const ops: VoxletAuthorEdit[] = [];
  for (const row of rows) {
    for (const key of row.keys) {
      ops.push({ op: 'recolor_visible', part: info.part, action: info.action, beat: row.beat,
        from: key.glyph, glyph, ...(!existing && !ops.length ? { color: to } : {}) });
    }
  }
  return [{ rep: info.rep, ops }];
}

/** Preserve the rule name and evidence, so a rejected edit can be corrected
 * without changing the original policy. */
export function rejection(trial: NonNullable<VoxletAuthorResult['trial']>) {
  const failed = Object.entries(trial.after?.checks ?? {}).find(([, f]) => f.status !== 'pass');
  if (failed) {
    const [key, { code, evidence }] = failed;
    const failures = evidence && typeof evidence === 'object' && 'failures' in evidence && evidence.failures;
    const message = Array.isArray(failures) && typeof failures[0] === 'string' ? failures[0] : code;
    return { key, message };
  }
  for (const track of trial.tracks) {
    if (track.playback_error) return { key: track.action, message: track.playback_error };
    const check = Object.entries(track.supplemental_checks ?? {}).find(([, f]) => f.status !== 'pass');
    if (check) return { key: check[0], message: check[1].code };
    if (track.uncovered.length) return { key: track.action, message: track.uncovered.join(', ') };
  }
  return { key: '', message: trial.stop };
}
