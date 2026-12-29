import type { VoxletLayerOverride } from '@voxlet/web';
import { ProjectProblem } from '../../shared/problem.ts';
import { mapTargets, type Source, type StudioProject } from './sources.ts';
import {
  choice, flag, hasBend, integer, name, parseCamera, parseStoryboard, record, scalar,
  type ActorState, type SceneState,
} from '../../playback/index.ts';

const PROJECT_VERSION = 3;
export const MAX_PROJECT_BYTES = 256 * 1024 * 1024; // Same input budget as the browser runtime.
const MANIFEST = 'project.json';
const BOARD = 'storyboard.json';
const ASSET_PATH = /^assets\/(0|[1-9]\d*)\.vxc$/;
const DRAWING_PATH = /^sources\/(0|[1-9]\d*)\.json$/;
const encode = (value: unknown) => new TextEncoder().encode(JSON.stringify(value));
const decode = (bytes: Uint8Array) => JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));

async function digest(bytes: Uint8Array) {
  const data = bytes.buffer instanceof ArrayBuffer ? bytes as Uint8Array<ArrayBuffer> : bytes.slice();
  const hash = await crypto.subtle.digest('SHA-256', data);
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, '0')).join('');
}

function dictionary<T>(raw: unknown, key: string, read: (v: unknown, id: string) => T): Record<string, T> {
  return Object.fromEntries(Object.entries(record(raw, key)).map(([id, v]) => [name(id, key), read(v, id)]));
}

function bend(raw: unknown): [number, number] | undefined {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw) || raw.length !== 2) throw Error('bend');
  const offset: [number, number] = [scalar(raw[0], 'bend'), scalar(raw[1], 'bend')];
  return hasBend(offset) ? offset : undefined;
}

function layer(raw: unknown, key: string): VoxletLayerOverride {
  const l = record(raw, key);
  const offset = bend(l.bend);
  return {
    dx: scalar(l.dx, 'dx'), dy: scalar(l.dy, 'dy'), scale: scalar(l.scale, 'scale', 0),
    angle: scalar(l.angle, 'angle'),
    frame: l.frame === undefined ? undefined : integer(l.frame, 'frame'),
    hidden: l.hidden === undefined ? undefined : flag(l.hidden, 'hidden'),
    ...(offset ? { bend: offset } : {}),
  };
}

function palette(raw: unknown): SceneState['palette'] {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw) || raw.length > 4) throw Error('Invalid material pairs');
  const seen = new Set<number>();
  return raw.map(pair => {
    if (!Array.isArray(pair) || pair.length !== 2) throw Error('Invalid material pair');
    const from = integer(pair[0], 'source material', 1, 255);
    if (seen.has(from)) throw Error('Duplicate material');
    seen.add(from);
    return [from, integer(pair[1], 'target material', 1, 255)];
  });
}

function parseActor(raw: unknown): ActorState {
  const s = record(raw, 'actor state');
  return {
    clip: s.clip === null ? null : name(s.clip, 'clip'),
    time: integer(s.time, 'time', 0, Number.MAX_SAFE_INTEGER),
    equipment: dictionary(s.equipment, 'equipment', (v, id) => v === null ? null : name(v, id)),
    palette: palette(s.palette),
    params: dictionary(s.params, 'params', (v, id) => scalar(v, id)),
    layers: dictionary(s.layers, 'layers', layer),
  };
}

function timeline(raw: unknown) {
  const t = record(raw, 'timeline');
  const scale = scalar(t.scale, 'playback speed', -6, 6);
  if (Math.abs(scale) < 0.1) throw Error('Invalid playback speed');
  return { timeMs: integer(t.timeMs, 'timeline time', 0, Number.MAX_SAFE_INTEGER), scale, tour: flag(t.tour, 'tour') };
}

function settings(s: Record<string, unknown>) {
  const t = record(s.transition, 'transition');
  const a = record(s.style, 'style');
  const u = record(s.surface, 'surface');
  return {
    night: scalar(s.night, 'night', 0, 1), upscale: integer(s.upscale, 'upscale', 1, 8),
    secondary: flag(s.secondary, 'secondary'), fitFrame: flag(s.fitFrame ?? false, 'fitFrame'),
    camera: parseCamera(s.camera),
    ...(s.timeline === undefined ? {} : { timeline: timeline(s.timeline) }),
    transition: {
      p1x: scalar(t.p1x, 'p1x'), p1y: scalar(t.p1y, 'p1y'), p2x: scalar(t.p2x, 'p2x'), p2y: scalar(t.p2y, 'p2y'),
      duration_ms: scalar(t.duration_ms, 'transition duration', 40, 2500),
      arc_strength: scalar(t.arc_strength, 'arc_strength', 0, 1.2),
      subframe_smooth: flag(t.subframe_smooth, 'subframe_smooth'), clip_morph: flag(t.clip_morph, 'clip_morph'),
    },
    style: {
      transparent_bg: flag(a.transparent_bg, 'transparent_bg'), parallax_strength: scalar(a.parallax_strength, 'parallax'),
      sprite_lighting: scalar(a.sprite_lighting, 'lighting'), dof_strength: scalar(a.dof_strength, 'dof'),
    },
    surface: {
      outline: u.outline === null ? null : flag(u.outline, 'outline'),
      lod_bias: scalar(u.lod_bias, 'lod_bias'), use_compute_skin: flag(u.use_compute_skin, 'use_compute_skin'),
    },
  };
}

function checkSource(bytes: Uint8Array, drawing?: Source['drawing']) {
  if (bytes[0] !== 86 || bytes[1] !== 88 || bytes[2] !== 67 || bytes[3] !== 49 ||
    bytes[4] !== 6 || bytes[5] !== 0) throw Error('Unsupported scene format. Choose a compatible .vxc file.');
  if (drawing && Object.values(drawing.documents).some(doc => doc.source?.schema_version !== 5))
    throw Error('Unsupported editable source format.');
}

function archiveScene(scene: SceneState) {
  const shared = settings(record(scene, 'scene'));
  const actor = scene.actor === '' ? '' : name(scene.actor, 'actor');
  const selected = parseActor(scene);
  if (!actor && !scene.actors) return { ...shared, actor, actors: {}, ...selected };
  const actors = dictionary(scene.actors ?? {}, 'actors', parseActor);
  if (!actor || actor === '*' || Object.hasOwn(actors, '*') || Object.hasOwn(actors, actor))
    throw Error('Invalid actor binding');
  return { ...shared, actor, actors: { ...actors, [actor]: selected } };
}

function parseScene(raw: unknown): SceneState {
  const s = record(raw, 'scene');
  const actors = dictionary(s.actors, 'actors', parseActor);
  if (s.actor === '' && !Object.keys(actors).length) return { ...settings(s), actor: '', ...parseActor(s) };
  const actor = name(s.actor, 'actor');
  if (!Object.hasOwn(actors, actor) || Object.hasOwn(actors, '*')) throw Error('Invalid actor binding');
  const selected = actors[actor];
  delete actors[actor];
  return { ...settings(s), actor, ...selected, ...(Object.keys(actors).length ? { actors } : {}) };
}

function budget(bytes: number) {
  if (bytes > MAX_PROJECT_BYTES) throw Error('Project exceeds 256 MiB');
}

export async function packProject(project: StudioProject, mode: 'local' | 'share') {
  const { zipSync } = await import('fflate');
  const paths = new Map<string, string>();
  const aliases = new Map<string, string>();
  const files: Record<string, Uint8Array> = {};
  const sources = [];
  let size = 0;
  for (const source of [project.primary, ...project.targets]) {
    if (mode === 'share' && source.localOnly) throw new ProjectProblem(
      `Local only · ${source.label}. Use Save copy.`, `「${source.label}」仅供本地使用，请选择「另存副本」。`);
    if (aliases.has(source.id)) throw Error(`Duplicate source · ${source.id}`);
    budget(source.bytes.byteLength);
    checkSource(source.bytes, source.drawing);
    const id: string = `source-${sources.length}`;
    aliases.set(source.id, id);
    const sha256 = await digest(source.bytes);
    const path = paths.get(sha256) ?? `assets/${paths.size}.vxc`;
    if (!paths.has(sha256)) {
      budget(size += source.bytes.byteLength);
      paths.set(sha256, path);
      files[path] = source.bytes;
    }
    const { label, notice, upscale, localOnly } = source;
    // Studio encodes the sprite's parallax capability in the source tag.
    const category = source.category === '2d-sprite' && source.hasParallax ? '2.5d-layer' : source.category;
    let drawing;
    if (source.drawing) {
      const entry: string = `sources/${sources.length}.json`;
      const data = encode(source.drawing);
      budget(size += data.length);
      files[entry] = data;
      drawing = { path: entry, sha256: await digest(data) };
    }
    sources.push({ id, path, sha256, drawing, label, category, notice, upscale, localOnly: Boolean(localOnly) });
  }
  const board = mapTargets(parseStoryboard(project.board), key => {
    const alias = aliases.get(key);
    if (!alias) throw Error(`Missing asset · ${key}`);
    return alias;
  });
  files[BOARD] = encode(board);
  files[MANIFEST] = encode({
    kind: 'voxlet-studio', version: PROJECT_VERSION, title: name(project.title.trim(), 'Title'),
    scene: archiveScene(project.scene), sources, storyboardSha256: await digest(files[BOARD]),
  });
  budget(size + files[BOARD].length + files[MANIFEST].length);
  // VXC bundles are already compressed. Stored entries also make input sizes checkable
  // before allocating any decompression buffers.
  const bytes = zipSync(files, { level: 0 });
  budget(bytes.byteLength);
  return new Blob([bytes], { type: 'application/zip' });
}

export async function unpackProject(blob: Blob): Promise<StudioProject> {
  budget(blob.size);
  const { unzipSync } = await import('fflate');
  const names = new Set<string>();
  let total = 0;
  const files = unzipSync(new Uint8Array(await blob.arrayBuffer()), {
    filter(file) {
      const path = file.name;
      if (path === 'animation.json') throw new ProjectProblem(
        'This is an image sequence. Choose a .voxlet.zip project.', '这是图片序列，请打开 .voxlet.zip 工程包。');
      if ((path !== MANIFEST && path !== BOARD && !ASSET_PATH.test(path) && !DRAWING_PATH.test(path)) || names.has(path) ||
        file.compression !== 0 || file.size !== file.originalSize) throw Error(`Invalid ZIP entry · ${path}`);
      budget(total += file.size);
      names.add(path);
      return true;
    },
  });
  if (!files[MANIFEST] || !files[BOARD]) throw Error('Incomplete Voxlet project');
  const manifest = record(decode(files[MANIFEST]), MANIFEST);
  if (manifest.kind !== 'voxlet-studio' || manifest.version !== PROJECT_VERSION)
    throw Error('Unsupported project version. Open this project with a compatible Voxlet release.');
  if (manifest.storyboardSha256 !== await digest(files[BOARD])) throw Error('Storyboard checksum mismatch');
  if (!Array.isArray(manifest.sources) || !manifest.sources.length) throw Error('Missing sources');

  const assets = new Map<string, Source>();
  const checked = new Map<string, string>();
  let drawings = 0;
  for (const raw of manifest.sources) {
    const s = record(raw, 'source');
    const id = name(s.id, 'source.id');
    const path = name(s.path, 'source.path');
    const bytes = files[path];
    if (!/^source-\d+$/.test(id) || assets.has(id) || !ASSET_PATH.test(path) || !bytes)
      throw Error(`Invalid source · ${id}`);
    const hash = checked.get(path) ?? await digest(bytes);
    if (s.sha256 !== hash) throw Error(`Asset checksum mismatch · ${path}`);
    checked.set(path, hash);
    let drawing: Source['drawing'];
    if (s.drawing !== undefined) {
      const ref = record(s.drawing, 'drawing');
      const entry = `sources/${id.slice('source-'.length)}.json`;
      const data = files[entry];
      if (ref.path !== entry || !data || ref.sha256 !== await digest(data))
        throw Error(`Drawing checksum mismatch · ${entry}`);
      const doc = decode(data);
      record(doc?.documents, 'documents');
      record(doc.cast, 'cast');
      if (doc.compilerVersion !== undefined) name(doc.compilerVersion, 'compiler version');
      drawing = doc;
      drawings++;
    }
    checkSource(bytes, drawing);
    const category = choice(s.category, ['2d-sprite', '2.5d-layer', '3d-voxel'], 'category');
    assets.set(id, {
      ...(drawing ? { drawing } : {}),
      id, bytes, label: name(s.label, 'label'), notice: typeof s.notice === 'string' ? s.notice : '',
      category: category === '2.5d-layer' ? '2d-sprite' : category,
      hasParallax: category === '2.5d-layer',
      upscale: integer(s.upscale, 'upscale', 1, 8), localOnly: flag(s.localOnly, 'localOnly'),
    });
  }
  const primary = assets.get('source-0');
  if (!primary || checked.size + drawings + 2 !== names.size)
    throw Error('Unexpected project assets');
  const targets = new Set<Source>();
  const board = mapTargets(parseStoryboard(decode(files[BOARD])), (id, i) => {
    const source = assets.get(id);
    if (!source) throw Error(`#${i + 1} · Missing source · ${id}`);
    if (source !== primary) targets.add(source);
    return id;
  });
  if (targets.size + 1 !== assets.size) throw Error('Unused sources');
  return {
    title: name(manifest.title, 'title'), scene: parseScene(manifest.scene),
    board, primary, targets: [...targets],
  };
}
