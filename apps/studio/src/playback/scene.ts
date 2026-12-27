import type {
  VoxletCamera, VoxletHostPacket as Packet, VoxletInspectionMeta as Meta, VoxletLayerOverride,
  VoxletStageHandle,
} from '@voxlet/web';
import { equipmentPackets, readEquipment, readOverrides, sameEquipment, sameTarget, type Equipment } from './equipment.ts';
import { checkPalette, samePalette, type Palette } from './palette.ts';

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
