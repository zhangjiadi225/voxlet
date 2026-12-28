import { authorEntity, openAuthoringSession, withAuthoringSession } from '@voxlet/web/runtime';
import type {
  VoxletEntitySource, VoxletPixelColors, WasmVoxletModule,
} from '@voxlet/web';
import { ProjectProblem } from '../../shared/problem.ts';
import { colorChanges, rejection } from './colors.ts';
import { hasPixelLayers, type Artwork, type Drawing } from '../../shared/drawing.ts';

type Session = Awaited<ReturnType<typeof openAuthoringSession>>;

const unavailable = () => new ProjectProblem(
  'Choose an editable entity with palette layers. A rendered card, live PNG or particle surface has no editable pixel keys.',
  '请选择带调色板图层的实体源稿。成品卡片、实时 PNG 图层和粒子表面没有可编辑的像素色键。');
const invalid = () => new ProjectProblem('Drawing does not match the saved scene.', '源稿与保存的场景不一致。');

export function pixelLayers(source: VoxletEntitySource, rep: string) {
  const view = source.representations[rep];
  if (view?.kind !== 'pixels' || view.live || !view.layers?.length) throw unavailable();
  return view.layers;
}

export function actorSource(drawing: Drawing, actor: string) {
  if (!Object.hasOwn(drawing.cast.actors, actor)) throw invalid();
  const alias = drawing.cast.actors[actor]?.asset;
  if (!Object.hasOwn(drawing.cast.assets, alias)) throw invalid();
  const ref = drawing.cast.assets[alias];
  const doc = drawing.documents[alias];
  if (!ref?.revision || ref.directory !== alias || !doc?.source || !doc.policy ||
      !Object.hasOwn(drawing.documents, alias)) throw invalid();
  return { ...doc, ...ref, revision: ref.revision };
}

export async function prepareDrawing(
  mod: WasmVoxletModule, artwork: Artwork, cast?: Drawing['cast'],
): Promise<{ drawing: Drawing; bytes: Uint8Array }> {
  const { source, policy } = artwork;
  const rep = cast?.assets.base?.rep ?? Object.keys(source.representations)
    .find(key => source.representations[key].kind === 'pixels' && !('live' in source.representations[key] &&
      source.representations[key].live));
  if (!rep) throw unavailable();
  pixelLayers(source, rep);
  return withAuthoringSession(mod, { source, policy }, (opened, execute) => {
    const { revision } = opened;
    const action = source.actions?.idle ? 'idle' : Object.keys(source.actions ?? {})[0] ?? '__rest';
    const drawing: Drawing = {
      compilerVersion: mod.sceneCompilerVersion?.(),
      cast: {
        id: source.entity_id,
        actors: { [source.entity_id]: { asset: 'base', action } },
        ...cast,
        assets: { base: { directory: 'base', revision, rep } },
      },
      documents: { base: { source, policy: opened.policy! } },
    };
    return { drawing, bytes: compileDrawing(mod, drawing, execute) };
  });
}

// Surface studies use the composer's pins, including any scenery. The
// imported cast is shared with the library and must stay revision-free.
export async function prepareStudy(
  mod: WasmVoxletModule, sources: Record<string, VoxletEntitySource>, cast: Drawing['cast'],
): Promise<{ bytes: Uint8Array; drawing?: Drawing }> {
  const source = sources.base;
  const view = source.representations[cast.assets.base.rep];
  if (Object.keys(cast.assets).length === 1 && view.kind === 'pixels' && !view.live) {
    return prepareDrawing(mod, { source, policy: {} }, cast);
  }
  const { files } = authorEntity(mod, { op: 'scene', cast, sources });
  const bytes = files.get('scene.vxc');
  if (!bytes) throw invalid();
  if (view.kind !== 'surface') return { bytes };
  const manifest = files.get('cast.json');
  if (!manifest) throw invalid();
  const pinned: Drawing['cast'] = JSON.parse(new TextDecoder().decode(manifest)).stage.cast;
  const assets = Object.fromEntries(Object.entries(cast.assets).map(([alias, ref]) => {
    const revision = pinned.assets[alias]?.revision;
    if (!revision || ref.directory !== alias || !sources[alias]) throw invalid();
    return [alias, { ...ref, revision }];
  }));
  const documents = Object.fromEntries(Object.keys(assets).map(alias => [alias, { source: sources[alias], policy: {} }]));
  return { bytes, drawing: { compilerVersion: mod.sceneCompilerVersion?.(), cast: { ...cast, assets }, documents } };
}

function compileDrawing(mod: WasmVoxletModule, drawing: Drawing, execute?: Session['execute']) {
  const { cast, documents } = drawing;
  const sources = Object.fromEntries(Object.entries(documents).map(([alias, doc]) => {
    if (!doc.policy || typeof doc.policy !== 'object' || !Object.hasOwn(cast.assets, alias)) throw invalid();
    return [alias, doc.source];
  }));
  for (const actor of Object.keys(cast.actors)) {
    const { source, rep } = actorSource(drawing, actor);
    if (source.representations[rep]?.kind !== 'surface') pixelLayers(source, rep);
  }
  // A single pinned document can use the already built session products.
  // After an actor forks, the multi-document composer verifies each revision.
  const aliases = Object.keys(sources);
  const directory = aliases[0];
  const { files } = execute && aliases.length === 1
    ? execute({ op: 'scene', cast, directory, revision: cast.assets[directory].revision!, export: true })
    : authorEntity(mod, { op: 'scene', cast, sources });
  const bytes = files.get('scene.vxc');
  if (!bytes) throw invalid();
  return bytes;
}

export async function checkDrawing(mod: WasmVoxletModule, drawing: Drawing, bytes: Uint8Array) {
  // Scene compilation alone does not validate the frozen check policy.
  const used = new Set(Object.values(drawing.cast.actors).map(a => a.asset));
  if (!used.size || used.size !== Object.keys(drawing.documents).length ||
      used.size !== Object.keys(drawing.cast.assets).length) throw invalid();
  // Rebuild a surface through the same composer that wrote it. This also
  // checks each requested revision. An empty policy adds no session checks.
  const palette = hasPixelLayers(drawing);
  let compiled;
  for (const alias of used) {
    const document = drawing.documents[alias];
    const revision = drawing.cast.assets[alias]?.revision;
    if (!document?.policy || typeof document.policy !== 'object' || Array.isArray(document.policy) || !revision)
      throw invalid();
    if (!palette && !Object.keys(document.policy).length) continue;
    await withAuthoringSession(mod, { ...document, revision }, (_, execute) => {
      if (palette && used.size === 1) compiled = compileDrawing(mod, drawing, execute);
    });
  }
  compiled ??= compileDrawing(mod, drawing);
  if (compiled.length !== bytes.length || compiled.some((v, i) => v !== bytes[i])) {
    const current = mod.sceneCompilerVersion?.();
    const saved = drawing.compilerVersion;
    if (saved && current && saved !== current) throw new ProjectProblem(
      `The drawing saved with Voxlet ${saved} does not match the scene rebuilt with ${current}. Open the original with ${saved}.`,
      `源稿由 Voxlet ${saved} 保存，当前 ${current} 重建的场景与原件不一致。请使用 ${saved} 打开原件。`);
    throw invalid();
  }
}

function forkActor(drawing: Drawing, actor: string, source: VoxletEntitySource, revision: string): Drawing {
  const { cast, documents } = drawing;
  const instance = cast.actors[actor];
  const original = instance.asset;
  let alias = original;
  if (Object.entries(cast.actors).some(([id, item]) => id !== actor && item.asset === original)) {
    let n = 1;
    do { alias = 'copy-' + n++; } while (Object.hasOwn(documents, alias));
  }
  return {
    cast: {
      ...cast,
      actors: { ...cast.actors, [actor]: { ...instance, asset: alias } },
      assets: { ...cast.assets, [alias]: { ...cast.assets[original], directory: alias, revision } },
    },
    documents: { ...documents, [alias]: { source, policy: documents[original].policy } },
  };
}

export interface Candidate {
  revision: string;
  bytes: Uint8Array;
  drawing: Drawing;
  eligible: boolean;
  review: boolean;
  configured: boolean;
  failure?: ReturnType<typeof rejection>;
  changes: ReturnType<typeof colorChanges>;
}

export async function startEdit(mod: WasmVoxletModule, drawing: Drawing, actor: string) {
  const { source, policy, revision, rep } = actorSource(drawing, actor);
  pixelLayers(source, rep);
  const session = await openAuthoringSession(mod, { source, policy, revision });
  return new DrawingEdit(mod, drawing, actor, rep, session);
}

/** A pending candidate is local to this dialog and cannot replace its base
 * unless this same session independently accepts the exact source revision. */
export class DrawingEdit {
  private pending?: string;
  private mod: WasmVoxletModule;
  private session: Session;
  readonly drawing: Drawing;
  readonly actor: string;
  readonly rep: string;
  readonly revision: string;

  constructor(mod: WasmVoxletModule, drawing: Drawing, actor: string, rep: string, session: Session) {
    this.mod = mod;
    this.drawing = drawing;
    this.actor = actor;
    this.rep = rep;
    this.session = session;
    this.revision = session.opened.revision;
  }

  colors(part: string, action: string) {
    const { result } = this.session.execute({ op: 'query', revision: this.revision,
      request: { op: 'pixel_colors', rep: this.rep, part, action } });
    const info = result.evidence?.pixel_colors;
    if (!info || result.revision !== this.revision) throw unavailable();
    return info;
  }

  discard() {
    if (this.pending) this.session.execute({ op: 'discard', candidate_revision: this.pending });
    this.pending = undefined;
  }

  preview(info: VoxletPixelColors, from: string, to: string, beats: number[]): Candidate {
    this.discard();
    const changes = colorChanges(info, from, to, beats);
    const { result } = this.session.execute({ op: 'trial', base_revision: this.revision, changes });
    const revision = result.candidate_revision;
    if (!revision || !result.trial) throw new ProjectProblem('No source pixels changed.', '没有可修改的源像素。');
    this.pending = revision;
    const exported = this.session.execute({ op: 'export', revision });
    const doc = exported.files.get(`sources/${revision}.json`);
    if (!doc) throw invalid();
    const source = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(doc));
    if (source.source_chunks) throw new ProjectProblem(
      'This source has external point blocks. Use the project editor.', '源稿引用外部分块，请在原项目中编辑。');
    const drawing = forkActor(this.drawing, this.actor, source, revision);
    drawing.compilerVersion = this.mod.sceneCompilerVersion?.();
    return { revision, bytes: compileDrawing(this.mod, drawing, this.session.execute), drawing, changes,
      eligible: result.trial.eligible, review: !!result.requires_visual_review, configured: result.trial.configured,
      failure: result.trial.eligible ? undefined : rejection(result.trial) };
  }

  accept(draft: Candidate) {
    if (this.pending !== draft.revision || !draft.eligible || draft.review) throw invalid();
    const { result } = this.session.execute({ op: 'accept', base_revision: this.revision,
      candidate_revision: draft.revision });
    if (result.revision !== draft.revision) throw invalid();
    this.pending = undefined;
  }

  close() {
    this.session.close();
  }
}
