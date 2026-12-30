import type {
  VoxletCamera, VoxletHostPacket as Packet, VoxletInspectionMeta as Meta, VoxletLayerInfo, VoxletStoryboardEvent,
  WasmVoxletEngineInstance as Engine, WasmVoxletModule,
} from '@voxlet/web';
import {
  applyScene, assertApplied, equipmentPackets, eventPacket, playbackClock,
  type Equipment, type SceneState,
} from '../../playback/index.ts';
import { lakeCanvas, renderLakeFrame, type LakeCanvas } from '../exporter/lake.ts';
import { featuredPresentation } from '../../registries/featured/presentation.ts';
import type { StudioProject } from './sources.ts';
import { cueProblem, ProjectProblem } from '../../shared/problem.ts';

function inspect(engine: Engine, actor?: string): Meta {
  if (actor !== undefined) engine.setInspectActor?.(actor);
  const meta = JSON.parse(engine.getInspectionMetaJson?.() || '{}') as Meta;
  if (!meta.bundleId || (actor !== undefined && meta.actorId !== actor)) throw Error(`Unknown actor · ${actor}`);
  return meta;
}

function send(engine: Engine, packet: Packet) {
  if (packet.cmd === 'setPixelUpscale' && engine.setPixelUpscale) engine.setPixelUpscale(packet.upscale);
  else engine.sendPacket(JSON.stringify(packet));
}

function liveLayers(engine: Engine, actor: string): VoxletLayerInfo[] {
  try {
    const layers = JSON.parse(engine.getLiveLayersJson?.(actor) ?? '[]');
    if (Array.isArray(layers) && layers.every(layer => layer && typeof layer === 'object')) return layers;
  } catch {
    // Unavailable inspection cannot confirm a bend or suppress an export warning.
  }
  return [];
}

function initialize(engine: Engine, scene: SceneState) {
  return applyScene({
    setInspectActor: id => engine.setInspectActor?.(id),
    getInspectionMeta: () => inspect(engine),
    getRuntimeCapabilities: () => JSON.parse(engine.getRuntimeCapabilitiesJson?.() ?? '{}'),
    getLiveLayers: engine.getLiveLayersJson ? id => liveLayers(engine, id) : undefined,
    sendPackets: packets => packets.forEach(packet => send(engine, packet)),
    setLayerOverride(id, part, edit) {
      if (!engine.setLayerOverrideJson) throw Error('Layer controls unavailable');
      engine.setLayerOverrideJson(id, part, JSON.stringify(edit));
    },
  }, scene);
}

export function inspectSource(mod: WasmVoxletModule, bytes: Uint8Array, actor?: string) {
  const engine = mod.WasmVoxletEngine.createHeadless?.();
  if (!engine) throw Error('Update Studio WASM to inspect projects');
  try {
    engine.loadVxc(bytes);
    const meta = inspect(engine);
    // A changed destination may no longer have the actor stored in the cue.
    // Expose its actual choices so the editor can repair the binding.
    return actor && actor !== meta.actorId && meta.actors?.some(a => a.id === actor)
      ? inspect(engine, actor) : meta;
  } finally {
    engine.free?.();
  }
}

function canMorph(meta: Meta) {
  return !meta.actors?.some(a => a.layerCanvas) &&
    (meta.sceneStats?.bricks || meta.sceneStats?.cards || meta.sceneStats?.surfels);
}

/** Resolve against decoded bundles. Failed imports and previews cannot replace the live stage. */
export function validateProject(mod: WasmVoxletModule, project: StudioProject, insertionMs?: number) {
  const engine = mod.WasmVoxletEngine.createHeadless?.();
  if (!engine) throw Error('Update Studio WASM to inspect projects');
  const { primary, targets, scene, board } = project;
  try {
    const sources = new Map([primary, ...targets].map(source => [source.id, source]));
    const destinations = new Map<string, Meta>();
    const particleCameras = new Map<number, VoxletCamera>();
    let camera = scene.camera;
    let current = primary;
    engine.loadVxc(primary.bytes);
    let meta = initialize(engine, scene);
    // Insertion follows existing cues with the same timestamp. The actor and
    // framing can change independently at morph and camera events.
    let binding = { id: current.id, meta, camera };
    let readyAt = 0;
    for (const [i, item] of board.events.entries()) {
      const { event: cue, time_ms: time } = item;
      try {
        if (time >= board.duration_ms) throw Error('Event outside playback');
        if (cue.kind === 'cross_form_morph') {
          if (time < readyAt) throw new ProjectProblem(
            'Overlapping morph. Move it after the previous one.', '上一段变形尚未结束，请推迟本次变形。');
          if (cue.duration_ms < 80 || cue.duration_ms > 4000) throw Error('Morph duration · 80–4000 ms');
          const target = sources.get(cue.target_bundle_path);
          if (!target || target.id === current.id) throw new ProjectProblem(
            'Choose a different target for the morph.', '请换一份不同的目标素材。');
          if (!canMorph(meta)) throw Error(`Cannot morph · ${current.label}`);
          engine.loadVxc(target.bytes);
          engine.setInspectActor?.('');
          meta = inspect(engine);
          if (!canMorph(meta)) throw Error(`Cannot morph · ${target.label}`);
          destinations.set(target.id, meta);
          if (meta.camera) camera = meta.camera;
          current = target;
          readyAt = time + cue.duration_ms;
        } else if ('actor_id' in cue) {
          if (time < readyAt) throw new ProjectProblem(
            `Target ready at ${readyAt} ms`, `变形尚未结束，请将角色事件移到 ${readyAt} 毫秒或之后。`);
          const id = cue.actor_id || meta.actorId;
          const selected = (meta.actors ?? []).filter(a => id === '*' || a.id === id);
          if (!selected.length) throw new ProjectProblem(`Unknown actor · ${id}`, `当前素材中找不到角色「${id}」。`);
          for (const actor of selected) {
            if (cue.kind === 'play_clip' && !actor.clips.some(c => c.id === cue.clip_id))
              throw new ProjectProblem(`${actor.id} has no clip “${cue.clip_id}”.`, `角色 ${actor.id} 没有动作「${cue.clip_id}」。`);
            if (cue.kind === 'set_socket_part') {
              const binding = actor.id === meta.actorId ? meta : inspect(engine, actor.id);
              equipmentPackets(binding, { [cue.socket_id]: cue.part_id ?? null });
            }
          }
        } else if (cue.kind === 'camera_preset') {
          if (!meta.cameraPresets?.some(c => c.id === cue.id)) throw new ProjectProblem(
            `Unknown camera · ${cue.id}`, `当前素材中找不到机位「${cue.id}」。`);
          send(engine, { cmd: 'selectPreset', id: cue.id });
          camera = inspect(engine).cameraGoal ?? camera;
        } else if (cue.kind === 'spawn_particle_burst' || cue.kind === 'set_particle_emitter') {
          particleCameras.set(i, camera);
        }
        if (insertionMs !== undefined && time <= insertionMs &&
          (cue.kind === 'cross_form_morph' || cue.kind === 'camera_preset')) {
          binding = { id: current.id, meta, camera };
        }
      } catch (error) {
        throw cueProblem(i, time, error);
      }
    }
    return { sources, destinations, particleCameras, binding };
  } finally {
    engine.free?.();
  }
}

// Only suppress a blank-frame warning when every drawable actor is layered and
// the simulator confirms its effective visibility at this exact sample. Other
// scene geometry, effects or unavailable inspection keep the warning intact.
export function hiddenLayerFrame(engine: Engine, meta: Meta) {
  const stats = meta.sceneStats;
  if (!stats?.actors || stats.chunks || stats.bricks || stats.surfels ||
      stats.actors !== meta.actors?.length || !engine.getLiveLayersJson) return false;
  return meta.actors.every(actor => {
    if (!actor.layerCanvas) return false;
    const layers = liveLayers(engine, actor.id);
    if (!layers.length) return false;
    if (!layers.some(l => l.mask != null || l.maskOnly)) return layers.every(l => l.hidden === true);
    // A mask-only drawing contributes alpha but has no visible pixels of its
    // own. A valid mask always names an unmasked layer on the same actor.
    const byPart = new Map(layers.map(l => [l.part, l]));
    const used = new Set(layers.map(l => l.mask));
    return byPart.size === layers.length && layers.every(layer => {
      if (!layer.part || typeof layer.part !== 'string' || typeof layer.hidden !== 'boolean') return false;
      if (layer.maskOnly) return layer.maskOnly === true && layer.mask == null && used.has(layer.part);
      if (layer.mask == null) return layer.hidden;
      const source = byPart.get(layer.mask);
      return !!source && source.mask == null && (layer.hidden || source.hidden);
    });
  });
}

export type Performance = {
  canvas: HTMLCanvasElement;
  render: (time: number) => void;
  allLayersHidden?: () => boolean;
  close: () => void;
};
export type FrameSize = { width: number; height: number };

export async function openRenderer(
  mod: WasmVoxletModule, size: FrameSize, upscale: number, signal: AbortSignal,
  step: 'stepDeterministic' | 'stepObserved' = 'stepDeterministic',
) {
  signal.throwIfAborted();
  const canvas = document.createElement('canvas');
  canvas.width = size.width;
  canvas.height = size.height;
  let engine: Engine;
  try {
    engine = await mod.WasmVoxletEngine.createOnCanvas(canvas, upscale);
  } catch (error) {
    canvas.remove();
    throw error;
  }
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    canvas.remove();
    engine.free?.();
  };
  if (signal.aborted || !engine[step]) {
    close();
    signal.throwIfAborted();
    throw Error('Frame stepping unavailable');
  }
  return { engine, canvas, close, get closed() { return closed; } };
}

// Copies receive new library IDs. Use the decoded scene to recover the
// viewport's colour and detail settings, including after a morph.
function present(engine: Engine, id: string, meta: Meta) {
  const look = featuredPresentation(id, meta.bundleId);
  engine.setRawSurfelColor?.(look?.raw ?? false);
  engine.setSurfelSampling?.(look?.sampling?.detail, look?.sampling?.particleBudget);
  return look;
}

export async function createPerformance(
  mod: WasmVoxletModule, project: StudioProject, size: FrameSize, signal: AbortSignal, particlesOnly = false,
): Promise<Performance> {
  signal.throwIfAborted();
  const { destinations, sources } = validateProject(mod, project);
  const { scene, board } = project;
  const renderer = await openRenderer(mod, size, scene.upscale, signal);
  const { engine, canvas, close } = renderer;
  let backdrop: LakeCanvas | undefined;
  try {
    // Leave room for motion on square and portrait output without changing the editor camera.
    const frameCamera = (camera: VoxletCamera) => scene.fitFrame ? {
      ...camera, ortho_height_voxels: camera.ortho_height_voxels * 1.22 * Math.max(1, size.height / size.width),
    } : camera;
    let actor = scene.actor;
    let style = { ...scene.style, transparent_bg: particlesOnly || board.transparent_bg };
    let night = scene.night;
    let onLake = false;
    let allLayersHidden: Performance['allLayersHidden'];
    if (particlesOnly) {
      if (!engine.loadEmptyStage) throw Error('Empty stage unavailable');
      engine.loadEmptyStage();
      send(engine, { cmd: 'setCamera', ...frameCamera(scene.camera) });
      send(engine, { cmd: 'setNightBlend', value: night });
    } else {
      engine.loadVxc(project.primary.bytes);
      const meta = initialize(engine, { ...scene, camera: frameCamera(scene.camera), style });
      onLake = !!present(engine, project.primary.id, meta)?.lake;
      if (meta.actors?.some(a => a.layerCanvas) && board.events.every(({ event }) =>
        ['play_clip', 'camera_preset', 'pixel_upscale', 'night_blend', 'set_render_style'].includes(event.kind))) {
        allLayersHidden = () => hiddenLayerFrame(engine, meta);
      }
    }
    const hasLake = onLake || [...destinations].some(([id, meta]) => featuredPresentation(id, meta.bundleId)?.lake);
    backdrop = !particlesOnly && !board.transparent_bg && hasLake
      ? await lakeCanvas(size, mod, signal) : undefined;
    signal.throwIfAborted();
    const applyStyle = () => send(engine, {
      cmd: 'setRenderStyle', ...style, transparent_bg: onLake || style.transparent_bg,
    });
    applyStyle();

    const dispatch = ({ event: cue }: VoxletStoryboardEvent) => {
      if (particlesOnly && cue.kind !== 'spawn_particle_burst' && cue.kind !== 'set_particle_emitter' &&
          cue.kind !== 'night_blend' && cue.kind !== 'set_render_style' && cue.kind !== 'pixel_upscale') return;
      if (cue.kind === 'cross_form_morph') {
        const target = sources.get(cue.target_bundle_path);
        if (!engine.morphToVxc || !target) throw Error(`Unavailable · ${cue.target_bundle_path}`);
        engine.morphToVxc(target.bytes, cue.duration_ms, cue.style);
        const destination = destinations.get(target.id)!;
        onLake = !!present(engine, target.id, destination)?.lake;
        actor = destination.actorId;
        if (scene.fitFrame && destination.camera)
          send(engine, { cmd: 'setCamera', ...frameCamera(destination.camera) });
        applyStyle();
        send(engine, { cmd: 'setNightBlend', value: night });
        return;
      }
      const packet = eventPacket(cue, actor);
      if (packet.cmd === 'setRenderStyle') {
        style = packet;
        return applyStyle();
      }
      if (packet.cmd === 'setNightBlend') night = packet.value;
      send(engine, packet);
    };
    const step = playbackClock(board.events, dt => {
      if (backdrop) renderLakeFrame(engine, dt);
      else engine.stepDeterministic!(dt);
    }, dispatch);
    return {
      canvas: backdrop?.canvas ?? canvas, allLayersHidden,
      close() { backdrop?.close(); close(); },
      render(time) {
        signal.throwIfAborted();
        if (renderer.closed) throw Error('Preview closed');
        step(time);
        backdrop?.draw(canvas, onLake && !style.transparent_bg ? night : undefined);
      },
    };
  } catch (error) {
    backdrop?.close();
    close();
    throw error;
  }
}

/** Two views of one frozen pose. The live actor does not change while the sheet renders. */
export async function renderLookbook(
  mod: WasmVoxletModule, project: StudioProject, choices: Equipment[], signal: AbortSignal,
  progress: (count: number) => void,
) {
  const tile = 256;
  const columns = Math.min(9, choices.length);
  const views = [project.scene.camera.yaw_rad, project.scene.camera.yaw_rad + Math.PI];
  const rows = Math.ceil(choices.length / columns) * views.length;
  const sheet = document.createElement('canvas');
  sheet.width = columns * tile;
  sheet.height = rows * tile;
  const ctx = sheet.getContext('2d');
  if (!ctx) throw Error('Canvas unavailable');
  const { scene } = project;
  const { engine, canvas, close } = await openRenderer(mod, { width: tile, height: tile }, scene.upscale, signal);
  try {
    engine.loadVxc(project.primary.bytes);
    initialize(engine, {
      ...scene, style: { ...scene.style, transparent_bg: true },
    });
    const bent = Object.values(scene.layers).some(edit => edit.bend !== undefined);
    for (const [i, look] of choices.entries()) {
      await new Promise<void>(r => requestAnimationFrame(() => r()));
      signal.throwIfAborted();
      const equipment = { ...scene.equipment, ...look };
      for (const packet of equipmentPackets(inspect(engine), equipment)) send(engine, packet);
      assertApplied({ ...scene, equipment }, inspect(engine), bent ? liveLayers(engine, scene.actor) : undefined);
      for (const [view, yaw_rad] of views.entries()) {
        send(engine, { cmd: 'setCamera', ...scene.camera, yaw_rad });
        engine.stepDeterministic!(0);
        const y = Math.floor(i / columns) + view * rows / views.length;
        ctx.drawImage(canvas, (i % columns) * tile, y * tile);
      }
      progress(i + 1);
    }
    const png = await new Promise<Blob>((resolve, reject) =>
      sheet.toBlob(blob => blob ? resolve(blob) : reject(Error('PNG unavailable')), 'image/png'));
    return { png, rows, columns, tile };
  } finally {
    close();
  }
}
