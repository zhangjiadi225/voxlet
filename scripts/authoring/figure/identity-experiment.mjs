// Shared manifest validation, CLI run setup, and entity runner helpers for figure identity studies.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';

export const assert = (cond, msg) => { if (!cond) throw new Error(msg); };
export const ms = (t0) => Number((performance.now() - t0).toFixed(3));
export const isObj = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
export const isStr = (v) => typeof v === 'string' && v.trim().length > 0;
export const isUInt = (v) => Number.isInteger(v) && v >= 0;
export const dirBytes = (dir) => readdirSync(dir, { withFileTypes: true }).reduce(
  (n, e) => n + (e.isDirectory() ? dirBytes(path.join(dir, e.name)) : statSync(path.join(dir, e.name)).size), 0,
);

export function validateCase(c, manifestDir, seenIds) {
  assert(isObj(c) && isStr(c.id) && /^[A-Za-z0-9_-]+$/.test(c.id) && !seenIds.has(c.id), `invalid case id: ${c?.id}`);
  seenIds.add(c.id);
  if (c.license != null) assert(typeof c.license === 'string', `${c.id}: invalid license`);
  assert(Array.isArray(c.sources) && c.sources.length > 0, `${c.id}: sources required`);
  const sourcePaths = c.sources.map((s, i) => {
    assert(isObj(s) && isStr(s.path) && typeof s.sha256 === 'string' && /^[0-9a-f]{64}$/i.test(s.sha256), `${c.id}: invalid source[${i}]`);
    const abs = path.resolve(manifestDir, s.path);
    assert(createHash('sha256').update(readFileSync(abs)).digest('hex') === s.sha256.toLowerCase(), `${c.id}: sha256 mismatch for ${s.path}`);
    return abs;
  });
  if (c.max_edge != null) assert(Number.isInteger(c.max_edge) && c.max_edge > 0, `${c.id}: invalid max_edge`);
  assert(Array.isArray(c.labels) && c.labels.length > 0, `${c.id}: labels required`);
  for (const l of c.labels) {
    assert(isObj(l) && isStr(l.part) && isStr(l.group), `${c.id}: label requires part and group`);
    if (l.rect !== undefined) assert(Array.isArray(l.rect) && l.rect.length === 4 && l.rect.every(isUInt) && l.rect[2] > 0 && l.rect[3] > 0, `${c.id}: invalid rect`);
    assert(l.expected === null || (Array.isArray(l.expected) && l.expected.every((p) => Array.isArray(p) && p.length === 2 && p.every(isUInt))), `${c.id}: invalid expected`);
  }
  if (c.paint != null) {
    const p = c.paint;
    assert(isObj(p) && isStr(p.part) && isStr(p.group) && Array.isArray(p.rgb) && p.rgb.length === 3 && p.rgb.every((n) => isUInt(n) && n <= 255), `${c.id}: invalid paint`);
    assert(c.labels.some((l) => l.part === p.part && l.group === p.group), `${c.id}: paint target not in labels`);
  }
  if (c.manual_relabels != null) assert(isUInt(c.manual_relabels), `${c.id}: invalid manual_relabels`);
  if (c.views != null) {
    assert(Array.isArray(c.views) && c.views.every((v) => isObj(v) && Array.isArray(v.view_deg) && v.view_deg.length === 2
      && v.view_deg.every(Number.isFinite) && (v.visible === null || typeof v.visible === 'boolean')), `${c.id}: invalid views`);
  }
  return sourcePaths;
}

export function prepareRun(argv, usage, runPrefix) {
  const [voxletBin, manifestArg, contextArg, extra] = argv;
  assert(voxletBin && manifestArg && contextArg && !extra, usage);
  const contextDir = realpathSync(contextArg);
  assert(statSync(contextDir).isDirectory() && contextDir.split(path.sep).includes('.context'), 'context folder must exist inside .context');
  const manifestPath = path.resolve(manifestArg);
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  assert(isObj(manifest) && Array.isArray(manifest.cases) && manifest.cases.length > 0, 'manifest requires non-empty cases');
  const seenIds = new Set();
  const validated = manifest.cases.map((c) => ({ c, sourcePaths: validateCase(c, path.dirname(manifestPath), seenIds) }));
  const runDir = mkdtempSync(path.join(contextDir, runPrefix));
  const summaryPath = path.join(runDir, 'summary.json');
  return { voxletBin, manifestPath, validated, runDir, summaryPath };
}

export function runEntity(voxletBin, sub, projectDir, reqDir, name, payload) {
  const reqFile = path.join(reqDir, `${name}.json`);
  writeFileSync(reqFile, JSON.stringify(payload));
  const t0 = performance.now();
  const out = execFileSync(voxletBin, ['entity', sub, projectDir, '--request', reqFile], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  return { data: JSON.parse(out), elapsedMs: ms(t0) };
}
