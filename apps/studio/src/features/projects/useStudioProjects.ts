import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import type { VoxletInspectionMeta, VoxletStageHandle, VoxletStoryboardSequence as Board } from '@voxlet/web';
import {
  AIRMAIL, createImportedVxcAsset, loadShanhaiDrawing, loadStudy,
  type StudioAsset, type StudioExample, type StyleStudy,
} from '../../registries';
import { triggerDownload, useI18n } from '../../shared';
import { loadStudioWasm } from '../../shared/studioWasm';
import { runSourceJob, verifyDrawings } from '../recolor';
import type { Drawing } from '../../shared/drawing';
import { MAX_PROJECT_BYTES, packProject, unpackProject } from './archive';
import { listWorks, openWork, removeWork, saveWork, type SavedWork } from './library';
import { createPerformance, inspectSource, renderLookbook, validateProject, type FrameSize } from './performance';
import { exportFrames, frameSize, transparentPass, type ParticleSelection } from './sequence';
import {
  collectProject, mapTargets, readSource, resolveAsset, sourceOf, type Source, type LoadedSource, type StudioProject,
} from './sources';
import {
  EMPTY_STORYBOARD, captureScene, captureView, sameTarget,
  type Equipment, type SceneSettings, type SceneState,
} from '../../playback';
import type { SessionDocument } from './session/document';
import { verifySessionSource } from './sessionPerformance';
import { usePreview } from './usePreview';
import { changeDestination, galleryEffects, particleSegment, reuseBoard, reuseParticleEffect } from './reuse';
import { problemText } from '../../shared/problem';
import { appendEffect, makeEffect, type EffectOptions } from './templates';
import { LibraryCache } from './libraryCache';
import { drawingProject, exampleProject, studyProject } from './examples';

interface Options {
  stage: RefObject<VoxletStageHandle | null>;
  asset: StudioAsset;
  assets: StudioAsset[];
  meta: VoxletInspectionMeta | null;
  settings: SceneSettings;
  board: Board;
  calibration: boolean;
  stopActions: () => void;
  status: (text: string) => void;
  open: (assets: StudioAsset[], board: Board, scene: SceneState) => void;
  addTargets: (assets: StudioAsset[]) => void;
}

function restoreAssets(project: StudioProject, keepSubject = false) {
  const ids = new Map<string, string>();
  if (keepSubject) ids.set(project.primary.id, project.primary.id);
  const sources = keepSubject ? project.targets : [project.primary, ...project.targets];
  const prefix = 'import-' + crypto.randomUUID();
  const assets = sources.map((source, i) => {
    const id = prefix + '-' + i;
    ids.set(source.id, id);
    return {
      ...createImportedVxcAsset(source.label, source.bytes), id, label: i || keepSubject ? source.label : project.title,
      sourceLabel: source.label, category: source.category, hasParallax: source.hasParallax, notice: source.notice,
      localOnly: source.localOnly, upscale: source.upscale, drawing: source.drawing,
    };
  });
  return { assets, board: mapTargets(project.board, key => ids.get(key)!) };
}

/** Only the studio's loaded asset can supply download permissions. */
export type SessionSource = Pick<Source, 'bytes' | 'label' | 'notice' | 'localOnly'>;

export function useStudioProjects({ stage, asset, assets, meta, board, settings, calibration, stopActions, status, open, addTargets }: Options) {
  const { tr, lang } = useI18n();
  const [titles, setTitles] = useState<Record<string, string>>({});
  const title = titles[asset.id] ?? asset.label;
  const setTitle = (value: string) => setTitles(prev => ({ ...prev, [asset.id]: value }));
  const [message, setMessage] = useState('');
  const [busy, setBusy] = useState('');
  const [works, setWorks] = useState<SavedWork[]>([]);
  const [session, setSession] = useState<SessionDocument & { source?: SessionSource }>();
  const [pendingSession, setPendingSession] = useState<SessionDocument>();
  const job = useRef<AbortController | null>(null);
  const loaded = useRef<LoadedSource | null>(null);
  // Local imports already own their bytes. Cache only registered downloads so a
  // preview, a subsequent save and an export resolve the same target.
  const [cache] = useState(() => new LibraryCache());
  const [downloadCount, setDownloadCount] = useState(0);
  const resolve = useCallback(async (target: StudioAsset, signal: AbortSignal) => {
    if (target.bundleBytes) return readSource(target, signal);
    const cached = cache.downloads.get(target.id);
    if (cached) {
      cache.touch(target.id);
      return cached;
    }
    const source = await readSource(target, signal);
    signal.throwIfAborted();
    cache.downloads.set(target.id, source);
    cache.touch(target.id);
    setDownloadCount(n => n + 1);
    return source;
  }, [cache]);

  const inspectBinding = useCallback(async (key: string | undefined, actor: string, signal: AbortSignal) => {
    const target = key ? resolveAsset(assets, key) : asset;
    const src = loaded.current;
    const bytes = target.id === src?.id ? src.bytes : (await resolve(target, signal)).bytes;
    const mod = await loadStudioWasm();
    signal.throwIfAborted();
    return inspectSource(mod, bytes, actor);
  }, [asset, assets, resolve]);
  const onSourceLoaded = (bytes: Uint8Array) => {
    loaded.current = { id: asset.id, bytes, generation: stage.current?.getInspectionMeta()?.loadGeneration };
  };
  const report = (text: string) => {
    setMessage(text);
    status(text);
  };

  // selectAsset is also used by deferred callbacks. Read the latest active
  // work, without turning a visit to an unedited asset into a paused project.
  const initialBoard = useRef(board);
  const draft = useRef<(existing: boolean) => SceneState | undefined>(() => undefined);
  draft.current = existing => {
    const src = loaded.current;
    if (calibration || !stage.current || !meta || src?.id !== asset.id ||
        src.generation !== meta.loadGeneration) return;
    try {
      const scene = captureScene(stage.current, meta, settings);
      if (existing || title !== asset.label || (board.events.length && board !== initialBoard.current) ||
          (scene.actors && (scene.clip || Object.keys(scene.actors).length)) ||
          scene.palette?.length || Object.keys(scene.equipment).length || Object.keys(scene.layers).length ||
          Object.keys(scene.params).length) return scene;
    } catch {
      // A transition is still loading. Keep the previous confirmed draft.
    }
  };

  const collect = async (sequence: Board, signal: AbortSignal) => {
    const src = loaded.current;
    if (!stage.current || !meta || !src || src.id !== asset.id || src.generation !== meta.loadGeneration)
      throw Error(tr('Wait for the scene to load', '请等待素材加载完毕'));
    if (calibration) throw Error(tr('Use the calibration controls for this scene', '请在校准面板操作此场景'));
    const scene = captureScene(stage.current, meta, settings);
    const project = await collectProject(title.trim() || asset.label, scene, sourceOf(asset, src.bytes), sequence, assets, signal, resolve);
    const current = stage.current?.getInspectionMeta();
    if (src !== loaded.current || !current || !sameTarget(current, meta)) throw Error(tr('Scene changed', '场景已切换'));
    return project;
  };

  const sessionSource = (): SessionSource | undefined => {
    const current = loaded.current;
    if (meta && current?.id === asset.id && meta.loadGeneration === current.generation) {
      const { bytes, label, notice, localOnly } = sourceOf(asset, current.bytes);
      return { bytes, label, notice, localOnly };
    }
  };
  const validateSessionBoard = async (document: SessionDocument, sequence: Board, signal: AbortSignal) => {
    const mod = await loadStudioWasm();
    const source = sessionSource()?.bytes;
    if (!source) throw Error(tr('Load the original scene first', '请先加载原场景'));
    await verifySessionSource(mod, source, document.cut, signal);
    const project = await collect(sequence, signal);
    signal.throwIfAborted();
    if (source !== sessionSource()?.bytes) throw Error(tr('Scene changed', '场景已切换'));
    validateProject(mod, project);
  };

  const create = async (sequence: Board, size: FrameSize, signal: AbortSignal) => {
    stopActions();
    const project = await collect(sequence, signal);
    return createPerformance(await loadStudioWasm(), project, size, signal);
  };
  const playback = usePreview(error => report(problemText(error, lang)));
  const preview = {
    ...playback, play: (sequence: Board) => playback.play(sequence, (size, signal) => create(sequence, size, signal)),
  };
  const cancel = useCallback(() => {
    job.current?.abort();
    job.current = null;
    setBusy('');
    preview.stop();
  }, [preview.stop]);

  useEffect(() => {
    let active = true;
    listWorks().then(items => { if (active) setWorks(items); })
      .catch(error => { if (active) setMessage(String(error)); });
    return () => { active = false; job.current?.abort(); };
  }, []);
  useEffect(() => {
    setMessage('');
  }, [asset.id]);

  const run = async (label: string, action: (signal: AbortSignal) => Promise<string | void>) => {
    cancel();
    const task = new AbortController();
    job.current = task;
    setBusy(label);
    setMessage('');
    try {
      const done = await action(task.signal);
      if (done && !task.signal.aborted) report(done);
    } catch (error) {
      if (!task.signal.aborted) report(problemText(error, lang));
    } finally {
      if (job.current === task) { job.current = null; setBusy(''); }
    }
  };

  const make = (options: EffectOptions, done: (copy: Board) => void, insertAt?: number) =>
    run(tr('Preparing…', '准备中…'), async signal => {
      const mod = await loadStudioWasm();
      signal.throwIfAborted();
      const target = options.effect === 'evolve' ? assets.find(a => a.id === options.target) : undefined;
      if (target) {
        const source = await resolve(target, signal);
        signal.throwIfAborted();
        options = { ...options, destination: inspectSource(mod, source.bytes) };
      }
      const current = stage.current?.getInspectionMeta();
      if (!current || !meta || !sameTarget(current, meta)) throw Error(tr('Scene changed', '场景已切换'));
      let subject = current;
      if (insertAt != null) {
        const { binding } = validateProject(mod, await collect(board, signal), insertAt);
        subject = { ...binding.meta, camera: binding.camera, cameraGoal: binding.camera };
      }
      const effect = makeEffect(options, subject, board);
      const sequence = insertAt == null ? effect : appendEffect(board, effect, insertAt);
      // Validate the whole composition, including earlier morphs, before replacing any cues.
      const project = await collect(sequence, signal);
      signal.throwIfAborted();
      validateProject(mod, project);
      done(project.board);
    });

  const retarget = (index: number, key: string, done: (copy: Board) => void) =>
    run(tr('Reading target…', '正在读取目标素材…'), async signal => {
      const cue = board.events[index]?.event;
      if (cue?.kind !== 'cross_form_morph') return;
      const to = await inspectBinding(key, '', signal);
      // An unresolved path imported from a plain storyboard must remain repairable.
      const from = await inspectBinding(cue.target_bundle_path, '', signal).catch(() => null);
      signal.throwIfAborted();
      done(changeDestination(board, index, key, from, to));
      if (!from) report(tr('Old target unavailable. Check the actors and particle positions.',
        '旧目标不可用，请检查后续角色和粒子位置。'));
    });

  const save = (download: boolean) => run(tr('Saving…', '保存中…'), async signal => {
    const project = await collect(board, signal);
    validateProject(await loadStudioWasm(), project);
    signal.throwIfAborted();
    if (download) {
      const blob = await packProject(project, 'share');
      signal.throwIfAborted();
      triggerDownload(blob, project.title + '.voxlet.zip');
      return tr('Project downloaded', '工程已下载');
    }
    const entry = await saveWork(project, signal);
    setWorks(prev => [entry, ...prev]);
    return tr('New local copy saved', '已保存本地副本');
  });

  const example = async (spec: StudioExample, signal: AbortSignal) => {
    const [mod, primary, target] = await Promise.all([
      loadStudioWasm(), resolve(resolveAsset(assets, spec.subject), signal),
      spec.target ? resolve(resolveAsset(assets, spec.target), signal) : undefined,
    ]);
    signal.throwIfAborted();
    return exampleProject(mod, spec, tr(spec.en, spec.zh), primary, target);
  };

  const study = async (spec: StyleStudy, signal: AbortSignal, vary = false) => {
    const [mod, { sources, cast }] = await Promise.all([loadStudioWasm(), loadStudy(spec.id)]);
    signal.throwIfAborted();
    const edit = vary && spec.variation;
    const input = edit ? { ...sources, base: edit.apply(sources.base) } : sources;
    const prepared = await runSourceJob({ op: 'study', sources: input, cast }, signal);
    if (prepared.kind !== 'study') throw Error('Missing study');
    signal.throwIfAborted();
    const title = tr(...spec.title) + (edit ? ' · ' + tr(...edit.label) : '');
    return studyProject(mod, cast, title, sources.base.license, prepared);
  };

  const loadLibraryStudy = (spec: StyleStudy, ready: (work: StudioProject) => void) =>
    run(tr(`Loading ${spec.caption[0]}…`, `正在载入「${spec.caption[1]}」…`), async signal => {
      const work = await study(spec, signal);
      signal.throwIfAborted();
      ready(work);
    });

  const openCopy = (project: StudioProject) => {
    const restored = restoreAssets(project);
    stopActions();
    open(restored.assets, restored.board, project.scene);
  };

  const openDrawing = (input?: File[] | string) => run(tr('Opening artwork…', '打开源稿中…'), async signal => {
    const mod = await loadStudioWasm();
    signal.throwIfAborted();
    let artwork = AIRMAIL.artwork;
    if (typeof input === 'string') {
      artwork = await loadShanhaiDrawing(input);
    } else if (input) {
      const files = input;
      const checks = files.find(f => f.name === 'checks.json');
      const entity = files.find(f => f !== checks && f.name.endsWith('.json'));
      if (!entity || !checks || files.length !== 2) throw Error(tr(
        'Select the entity JSON and checks.json together.', '请同时选择实体源稿和 checks.json。'));
      if (entity.size + checks.size > MAX_PROJECT_BYTES) throw Error('Project exceeds 256 MiB');
      artwork = { source: JSON.parse(await entity.text()), policy: JSON.parse(await checks.text()) };
      if (!artwork.policy || !artwork.source?.representations) throw Error(tr('Invalid source or policy.', '源稿或检查规则无效。'));
    }
    signal.throwIfAborted();
    const prepared = await runSourceJob({ op: 'prepare', artwork, cast: input ? undefined : AIRMAIL.cast }, signal);
    if (prepared.kind !== 'prepared') throw Error('Could not prepare the drawing');
    signal.throwIfAborted();
    const name = input ? artwork.source.display_name || artwork.source.entity_id : tr(AIRMAIL.en, AIRMAIL.zh);
    openCopy(drawingProject(mod, prepared.drawing, prepared.bytes, name));
  });

  const colorBase = () => {
    cancel();
    stopActions();
    const src = loaded.current;
    if (!meta || !asset.drawing || !stage.current || src?.id !== asset.id || src.generation !== meta.loadGeneration)
      throw Error(tr('Wait for the scene to load', '请等待素材加载完毕'));
    const { scene, cursorTime, cursorClip } = captureView(stage.current, meta, settings);
    // The drawing editor needs the visible action even if the project inherits it.
    return { src, scene, view: { ...scene, clip: cursorClip }, cursorTime, drawing: asset.drawing, board, title };
  };

  const applyColor = (base: ReturnType<typeof colorBase>, drawing: Drawing, bytes: Uint8Array,
    color: string) => run(tr('Applying…', '正在应用…'), async signal => {
    const mod = await loadStudioWasm();
    const project = await collect(board, signal);
    signal.throwIfAborted();
    if (loaded.current !== base.src || asset.drawing !== base.drawing || base.board !== board ||
        project.scene.actor !== base.scene.actor || title !== base.title)
      throw Error(tr('The source changed. Start the edit again.', '源稿或分镜已变更，请重新试改。'));
    const scene = base.scene;
    const primary = { ...project.primary, drawing, bytes };
    validateProject(mod, { ...project, primary, scene });
    const id = 'import-' + crypto.randomUUID();
    const name = title.trim() || asset.sourceLabel || asset.label;
    const label = name.replace(/ · #[\da-f]{6}$/i, '') + ' · ' + color.toUpperCase();
    const next: StudioAsset = {
      ...createImportedVxcAsset(label, bytes), label, id, drawing, sourceLabel: primary.label,
      previousColorId: asset.id, notice: primary.notice, category: primary.category, hasParallax: primary.hasParallax,
      localOnly: primary.localOnly, upscale: primary.upscale,
    };
    const cues = mapTargets(project.board, key => key === asset.id ? id : key);
    open([next], cues, scene);
  });

  const reopen = (input: File | string) => run(tr('Opening…', '打开中…'), async signal => {
    if (input instanceof File && input.size > MAX_PROJECT_BYTES) throw Error('Project exceeds 256 MiB');
    const project = typeof input === 'string' ? await openWork(input) : await unpackProject(input);
    const mod = await loadStudioWasm();
    signal.throwIfAborted();
    await verifyDrawings([project.primary, ...project.targets], signal);
    signal.throwIfAborted();
    validateProject(mod, project);
    openCopy(project);
  });

  const openOriginal = (spec: StudioExample) => run(tr('Opening storyboard…', '打开分镜中…'), async signal => {
    const project = await example(spec, signal);
    signal.throwIfAborted();
    openCopy(project);
  });

  const reuse = (input: File | string | StudioExample, done: (copy: Board) => void, at?: number) =>
    run(tr('Checking cues…', '检查分镜中…'), async signal => {
      if (input instanceof File && input.size > MAX_PROJECT_BYTES) throw Error('File exceeds 256 MiB');
      const segment = input instanceof File && /\.json$/i.test(input.name);
      const work = segment ? undefined : typeof input === 'string' ? await openWork(input)
        : input instanceof File ? await unpackProject(input) : await example(input, signal);
      const particles = segment ? JSON.parse(await input.text()) : undefined;
      const current = await collect(at == null ? { ...board, events: [] } : board, signal);
      const mod = await loadStudioWasm();
      signal.throwIfAborted();
      const binding = at == null ? undefined : validateProject(mod, current, at).binding;
      // Give incoming dependencies their own identities before joining two
      // works. Independent archives both use source-0, source-1, etc.
      let effect: Board;
      let incoming: StudioAsset[] = [];
      if (work) {
        await verifyDrawings(work.targets, signal);
        signal.throwIfAborted();
        const restored = restoreAssets(work, true);
        incoming = restored.assets;
        // Built-in stories lend their particle cues. Saved and imported projects
        // retain all their camera, action and morph cues.
        const cues = typeof input === 'string' || input instanceof File
          ? restored.board : galleryEffects(work, validateProject(mod, work).particleCameras);
        effect = reuseBoard({ ...work, board: cues }, current, binding && {
          id: binding.id, actor: binding.meta.actorId, camera: binding.camera,
        });
      } else {
        effect = reuseParticleEffect(particles, current.board, binding?.camera ?? current.scene.camera);
      }
      const next = at == null ? effect : appendEffect(current.board, effect, at);
      const targets = [...current.targets, ...incoming.map(a => sourceOf(a, a.bundleBytes!))];
      validateProject(mod, { ...current, board: next, targets });
      if (incoming.length) addTargets(incoming);
      done(next);
    });

  const remove = (work: SavedWork) => {
    if (!window.confirm(tr(`Delete “${work.title}” from this browser?`, `从此浏览器删除「${work.title}」？`))) return;
    void run(tr('Deleting…', '删除中…'), async () => {
      await removeWork(work.id);
      setWorks(prev => prev.filter(w => w.id !== work.id));
    });
  };

  const lookbook = async (choices: Equipment[], signal: AbortSignal, progress: (count: number) => void) => {
    cancel();
    stopActions();
    const project = await collect(EMPTY_STORYBOARD, signal);
    return renderLookbook(await loadStudioWasm(), project, choices, signal, progress);
  };

  const extract = (start: number, end: number) => run(tr('Extracting…', '提取中…'), async signal => {
    const project = await collect(board, signal);
    const mod = await loadStudioWasm();
    signal.throwIfAborted();
    const { particleCameras } = validateProject(mod, project);
    const clip = particleSegment(project.board, particleCameras, start, end);
    triggerDownload(new Blob([JSON.stringify(clip)], { type: 'application/json' }), project.title + '.effect.json');
    return tr(`Saved ${clip.events.length} editable particle cues`, `已提取 ${clip.events.length} 条可编辑粒子事件`);
  });

  const frames = (burstIndex?: ParticleSelection) => run(tr('Preparing…', '准备中…'), async signal => {
    stopActions();
    const source = await collect(board, signal);
    const mod = await loadStudioWasm();
    signal.throwIfAborted();
    const camera = typeof burstIndex === 'number' ? validateProject(mod, source).particleCameras.get(burstIndex) : undefined;
    const project = transparentPass(source, burstIndex, camera);
    const size = frameSize(project.board.aspect);
    const player = await createPerformance(mod, project, size, signal, burstIndex != null);
    try {
      const { blob, review } = await exportFrames(player, project.board, signal, (n, total) => {
        if (!signal.aborted) setBusy(`PNG · ${n} / ${total}`);
      }, burstIndex != null);
      signal.throwIfAborted();
      const suffix = burstIndex === 'track' ? '.particles.zip' : burstIndex == null ? '.frames.zip' : '.burst.zip';
      triggerDownload(blob, project.title + suffix);
      const warnings = [];
      if (review.expected_empty.length) warnings.push(tr(
        `${review.expected_empty.length} expected transparent frames`, `${review.expected_empty.length} 帧按设计透明`));
      if (review.review_empty.length) warnings.push(tr(
        `${review.review_empty.length} empty frames to check`, `${review.review_empty.length} 帧全透明，请复查`));
      if (review.touching_edge.length) warnings.push(tr(
        `${review.touching_edge.length} frames touch the edge`, `${review.touching_edge.length} 帧触边`));
      return [tr('PNG frames downloaded', '已下载透明序列'), ...warnings].join(' · ');
    } finally {
      player.close();
    }
  });

  return {
    cache, downloadCount, title, setTitle, works, busy, message, report, dismiss: () => setMessage(''), save, reopen, reuse, remove, extract, frames,
    preview, cancel, onSourceLoaded, inspectBinding, retarget, create, make, lookbook, openOriginal, loadLibraryStudy, openCopy,
    session, setSession, pendingSession, setPendingSession, sessionSource, validateSessionBoard, stage,
    calibration, draft, fitFrame: settings.fitFrame, openDrawing, colorBase, applyColor,
  };
}
