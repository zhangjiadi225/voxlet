import type {
  VoxletCamera, VoxletHostPacket as Packet, VoxletInspectionMeta as Meta, VoxletLayerOverride,
  VoxletStageHandle, VoxletStoryboardSequence as Board,
} from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { equipmentPackets, readEquipment, readOverrides, sameEquipment, sameTarget, type Equipment } from './equipment.ts';
import { checkPalette, samePalette, type Palette } from './palette.ts';
import { parseStoryboard } from './storyboard.ts';

export interface SceneSettings {
  night: number;
  upscale: number;
  secondary: boolean;
  fitFrame: boolean;
  transition: Omit<Extract<Packet, { cmd: 'setTransitionConfig' }>, 'cmd'>;
  style: Omit<Extract<Packet, { cmd: 'setRenderStyle' }>, 'cmd'>;
  surface: Omit<Extract<Packet, { cmd: 'setSurfelStyle' }>, 'cmd'>;
}

export interface SceneState extends SceneSettings {
  actor: string;
  camera: VoxletCamera;
  clip: string | null;
  time: number;
  equipment: Equipment;
  palette?: Palette;
  params: Record<string, number>;
  layers: Record<string, VoxletLayerOverride>;
}

export type Source = Pick<StudioAsset, 'id' | 'category' | 'label' | 'notice' | 'upscale' | 'localOnly' | 'drawing'> & {
  bytes: Uint8Array;
};

export interface StudioProject {
  title: string;
  scene: SceneState;
  board: Board;
  primary: Source;
  targets: Source[];
}

export interface LoadedSource {
  id: string;
  bytes: Uint8Array;
  generation?: number;
}

export function sourceOf(asset: StudioAsset, bytes: Uint8Array): Source {
  // Keep editor thumbnails, object URLs and calibration reference images out of the project.
  const { id, category, sourceLabel, label, notice, upscale, localOnly } = asset;
  return { id, category, label: sourceLabel ?? label, notice, upscale, localOnly, bytes, drawing: asset.drawing };
}

export function captureScene(stage: VoxletStageHandle, expected: Meta, settings: SceneSettings): SceneState {
  return captureView(stage, expected, settings).scene;
}

/** Pick a beat from the visible pose, and seek from the unwrapped clock to keep
 * return directions and held end poses. Both belong to the same actor sample. */
export function captureView(stage: VoxletStageHandle, expected: Meta, settings: SceneSettings) {
  const meta = stage.getInspectionMeta();
  const t = stage.getPlaybackTelemetry();
  if (!meta?.camera || !sameTarget(meta, expected)) throw Error('Scene changed');
  if (meta.clips.length && (!t || t.actorId !== meta.actorId || t.loadGeneration !== meta.loadGeneration))
    throw Error('Waiting for the selected actor');
  const clip = t?.clockClipId ?? t?.resolvedClipId ?? t?.clipId;
  if (meta.clips.length && !meta.clips.some(c => c.id === clip)) throw Error(`Unknown clip · ${clip}`);

  const layers = stage.getLiveLayers(meta.actorId)
    .filter(l => l.dx || l.dy || l.angle || l.scale !== 1 || l.hiddenOverride != null || l.frameOverride != null)
    .map(l => [l.part, {
      dx: l.dx, dy: l.dy, angle: l.angle, scale: l.scale,
      frame: l.frameOverride ?? undefined, hidden: l.hiddenOverride ?? undefined,
    }]);
  const cursorTime = t ? Math.max(0, Math.floor(t.sampledTimeMs ?? t.clipClockMs)) : 0;
  const scene: SceneState = {
    ...settings, camera: meta.cameraGoal ?? meta.camera, actor: meta.actorId, clip: meta.clips.length ? clip! : null,
    // A playing clip starts at zero on every replay. Pause to pin an exact starting pose.
    time: t?.paused ? Math.max(0, Math.floor(t.requestedTimeMs ?? cursorTime)) : 0,
    equipment: readEquipment(meta), palette: meta.materialPalette?.overrides,
    params: readOverrides(meta), layers: Object.fromEntries(layers),
  };
  return { scene, cursorTime };
}

export function scenePackets(scene: SceneState, meta: Meta): Packet[] {
  const actor_id = scene.actor;
  if (meta.actorId !== actor_id) throw Error(`Unknown actor · ${actor_id}`);
  const packets: Packet[] = [
    { cmd: 'setCamera', ...scene.camera },
    { cmd: 'setTransitionConfig', ...scene.transition },
    { cmd: 'setNightBlend', value: scene.night },
    { cmd: 'setRenderStyle', ...scene.style },
    { cmd: 'setSurfelStyle', ...scene.surface },
    { cmd: 'setSecondaryMotion', enabled: scene.secondary,
      breathing_amp: scene.secondary ? 0.35 : 0, sway_amp: scene.secondary ? 0.035 : 0 },
  ];
  if (scene.clip) {
    if (!meta.clips.some(c => c.id === scene.clip)) throw Error(`Unknown clip · ${scene.clip}`);
    packets.push({ cmd: 'seekActorTimeMs', actor_id, clip_id: scene.clip, time_ms: scene.time });
  }
  for (const [name, value] of Object.entries(scene.params)) {
    packets.push({ cmd: 'setAgentParam', actor_id, name, value });
  }
  if (actor_id) packets.push(...equipmentPackets(meta, scene.equipment));
  if (scene.palette?.length || meta.materialPalette?.overrides.length) {
    const remap = scene.palette ?? [];
    checkPalette(meta.materialPalette?.slots ?? [], remap);
    packets.push({ cmd: 'setActorPalette', actor_id, remap });
  }
  return packets;
}

export function assertApplied(scene: SceneState, meta: Meta | null) {
  if (!meta || meta.actorId !== scene.actor || !sameEquipment(scene.equipment, readEquipment(meta)))
    throw Error('Actor or equipment mismatch');
  if (!samePalette(scene.palette ?? [], meta.materialPalette?.overrides ?? [])) throw Error('Material mismatch');
  const params = readOverrides(meta);
  for (const [key, value] of Object.entries(scene.params)) {
    if (!Object.hasOwn(params, key) || Math.fround(params[key]) !== Math.fround(value)) throw Error(`Parameter rejected · ${key}`);
  }
}

export function restoreScene(stage: VoxletStageHandle, scene: SceneState) {
  stage.setInspectActor(scene.actor);
  const meta = stage.getInspectionMeta();
  if (!meta) throw Error('Scene not ready');
  stage.setPixelUpscale(scene.upscale);
  stage.sendPackets(scenePackets(scene, meta));
  for (const [key, edit] of Object.entries(scene.layers)) stage.setLayerOverride(scene.actor, key, edit);
  stage.stepDeterministic(0);
  assertApplied(scene, stage.getInspectionMeta());
}

// Legacy boards used a registered URL or a label. Resolve them once, never fetch a
// path taken directly from a user's JSON file or assume a duplicate label is unique.
export function resolveAsset(assets: StudioAsset[], key: string) {
  const exact = assets.find(a => a.id === key);
  if (exact) return exact;
  const matches = assets.filter(a => a.bundleUrl === key || a.label === key);
  if (matches.length !== 1) throw Error(`${matches.length ? 'Ambiguous' : 'Missing'} · ${key}`);
  return matches[0];
}

export function mapTargets(board: Board, resolve: (key: string, index: number) => string): Board {
  return {
    ...board, events: board.events.map((item, i) => {
      const event = item.event;
      return event.kind === 'cross_form_morph' ? {
        ...item, event: { ...event, target_bundle_path: resolve(event.target_bundle_path, i) },
      } : item;
    }),
  };
}

export async function readSource(asset: StudioAsset, signal: AbortSignal): Promise<Source> {
  signal.throwIfAborted();
  let bytes = asset.bundleBytes;
  if (!bytes && asset.bundleUrl) {
    const response = await fetch(asset.bundleUrl, { signal });
    if (!response.ok) throw Error(`${asset.label} · HTTP ${response.status}`);
    bytes = new Uint8Array(await response.arrayBuffer());
  }
  if (!bytes?.length) throw Error(`Missing .vxc · ${asset.label}`);
  signal.throwIfAborted();
  return sourceOf(asset, bytes);
}

export async function collectProject(
  title: string, scene: SceneState, primary: Source, board: Board, assets: StudioAsset[], signal: AbortSignal,
  resolve = readSource,
): Promise<StudioProject> {
  const resolved = new Map<string, StudioAsset>();
  const canonical = mapTargets(parseStoryboard(board), (key, i) => {
    try {
      const target = resolveAsset(assets, key);
      if (target.id !== primary.id) resolved.set(target.id, target);
      return target.id;
    } catch (error) {
      throw Error(`#${i + 1} · ${(error as Error).message}`);
    }
  });
  const targets: Source[] = [];
  for (const asset of resolved.values()) targets.push(await resolve(asset, signal));
  signal.throwIfAborted();
  return { title, scene, primary, board: canonical, targets };
}
