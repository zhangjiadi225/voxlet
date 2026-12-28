import type {
  VoxletCamera, VoxletHostPacket as Packet, VoxletInspectionMeta as Meta, VoxletLayerOverride,
  VoxletInspectionClip, VoxletStageHandle,
} from '@voxlet/web';
import { ProjectProblem } from '../shared/problem.ts';
import { equipmentPackets, readEquipment, readOverrides, sameEquipment, sameTarget, type Equipment } from './equipment.ts';
import { checkPalette, samePalette, type Palette } from './palette.ts';

export type SeekScope = 'actor' | 'group' | 'scene';

export function seekScope(meta: Meta | null, choice: SeekScope): SeekScope {
  if (choice === 'group' && meta?.actors?.find(a => a.id === meta.actorId)?.syncGroup) return 'group';
  if (choice === 'scene' && meta?.actors?.length && meta.actors.every(a => a.controllable && a.clipCount)) return 'scene';
  return 'actor';
}

/** A linked seek moves the world and samples the group's active clips in one
 * packet. An isolated actor edit can switch clips without moving the world. */
export function timelineSeek(meta: Meta, clip: string, timeMs: number, scope: SeekScope = 'group'): Packet {
  const group = scope === 'scene' ? '*' : scope === 'group' && meta.actors?.find(a => a.id === meta.actorId)?.syncGroup;
  if (group) return { cmd: 'seekTimeline', group, time_ms: timeMs };
  return { cmd: 'seekActorTimeMs', actor_id: meta.actorId, clip_id: clip, time_ms: timeMs };
}

/** The film strip is in drawing order, even when the scene clock leads it. */
export function drawingSceneTime(meta: Meta, clip: VoxletInspectionClip, drawingMs: number): number {
  const phase = meta.actors?.find(a => a.id === meta.actorId)?.phaseMs ?? 0;
  const local = drawingMs - phase;
  if (local >= 0) return local;
  const duration = Math.max(16, clip.durationMs);
  if (clip.loopMode === 'Loop') return (local % duration + duration) % duration;
  if (clip.loopMode === 'PingPong') return Math.max(0, 2 * duration - drawingMs - phase);
  return 0;
}

export interface SceneSettings {
  night: number;
  upscale: number;
  secondary: boolean;
  fitFrame: boolean;
  transition: Omit<Extract<Packet, { cmd: 'setTransitionConfig' }>, 'cmd'>;
  style: Omit<Extract<Packet, { cmd: 'setRenderStyle' }>, 'cmd'>;
  surface: Omit<Extract<Packet, { cmd: 'setSurfelStyle' }>, 'cmd'>;
}

export interface ActorState {
  clip: string | null;
  time: number;
  equipment: Equipment;
  palette?: Palette;
  params: Record<string, number>;
  layers: Record<string, VoxletLayerOverride>;
}

export interface SceneState extends SceneSettings, ActorState {
  actor: string;
  camera: VoxletCamera;
  timeline?: { timeMs: number; scale: number; tour: boolean };
  /** The focused actor has the fields above. Only other edited actors live here. */
  actors?: Record<string, ActorState>;
}

function captureCast(stage: VoxletStageHandle, meta: Meta) {
  const edits = stage.getActorOverrides?.();
  if (!edits) throw new ProjectProblem(
    'Update the Studio runtime to save all actors.', '请更新工作台运行时，以便保存全部角色的修改。');
  if (edits.loadGeneration !== meta.loadGeneration) throw Error('Scene changed');
  const ids = new Set(meta.actors?.map(a => a.id));
  if (!ids.has(meta.actorId)) throw Error('Scene changed');
  const states = new Map<string, ActorState>();
  for (const { actorId, clipId, timeMs, ...state } of edits.actors) {
    if (!ids.delete(actorId)) throw Error(`Invalid actor · ${actorId}`);
    states.set(actorId, { ...state, clip: clipId, time: timeMs });
  }
  // Merely inspecting another actor must not pin its animated layers, current
  // locomotion or clock. The original asset owns everything without an override.
  const focused = states.get(meta.actorId) ?? { clip: null, time: 0, equipment: {}, layers: {}, params: {}, palette: [] };
  states.delete(meta.actorId);
  return { ...focused, actors: Object.fromEntries(states) };
}

function readScene(stage: VoxletStageHandle, expected: Meta, settings: SceneSettings) {
  const meta = stage.getInspectionMeta();
  if (!meta?.camera || !sameTarget(meta, expected)) throw Error('Scene changed');
  const clock = meta.timeline;
  const timeline = clock && (clock.scale !== 1 || clock.tour || (clock.paused && clock.timeMs > 0))
    ? { timeMs: clock.paused || clock.scale < 0 ? clock.timeMs : 0, scale: clock.scale, tour: clock.tour }
    : undefined;
  const base = { ...settings, camera: meta.cameraGoal ?? meta.camera, actor: meta.actorId, timeline };
  const cast = meta.actors && meta.actors.length > 1 ? captureCast(stage, meta) : null;
  return { meta, base, cast };
}

export function captureScene(stage: VoxletStageHandle, expected: Meta, settings: SceneSettings): SceneState {
  const { meta, base, cast } = readScene(stage, expected, settings);
  return { ...base, ...(cast ?? captureActor(stage, meta, readPose(stage, meta))) };
}

/** Pick a beat from the visible pose, and seek from the unwrapped clock to keep
 * return directions and held end poses. Both belong to the same actor sample. */
function readPose(stage: VoxletStageHandle, meta: Meta) {
  const t = stage.getPlaybackTelemetry();
  if (meta.clips.length && (!t || t.actorId !== meta.actorId || t.loadGeneration !== meta.loadGeneration))
    throw Error('Waiting for the selected actor');
  const clip = t?.clockClipId ?? t?.resolvedClipId ?? t?.clipId;
  if (meta.clips.length && !meta.clips.some(c => c.id === clip)) throw Error(`Unknown clip · ${clip}`);

  const cursorTime = t ? Math.max(0, Math.floor(t.sampledTimeMs ?? t.clipClockMs)) : 0;
  // Forward replay restarts the group. Reverse starts at the saved pose.
  const actor = meta.actors?.find(a => a.id === meta.actorId);
  const time = t && (t.paused || t.timeScale < 0) ? Math.max(0, Math.floor(t.requestedTimeMs ?? cursorTime))
    : actor?.syncGroup ? actor.phaseMs ?? 0 : 0;
  return { cursorTime, time, clip: meta.clips.length ? clip! : null };
}

function captureActor(stage: VoxletStageHandle, meta: Meta, { clip, time }: ReturnType<typeof readPose>): ActorState {
  const layers = stage.getLiveLayers(meta.actorId)
    .filter(l => l.dx || l.dy || l.angle || l.scale !== 1 || l.hiddenOverride != null || l.frameOverride != null)
    .map(l => [l.part, {
      dx: l.dx, dy: l.dy, angle: l.angle, scale: l.scale,
      frame: l.frameOverride ?? undefined, hidden: l.hiddenOverride ?? undefined,
    }]);
  return {
    clip, time, equipment: readEquipment(meta), palette: meta.materialPalette?.overrides,
    params: readOverrides(meta), layers: Object.fromEntries(layers),
  };
}

export function captureView(stage: VoxletStageHandle, expected: Meta, settings: SceneSettings) {
  const { meta, base, cast } = readScene(stage, expected, settings);
  const pose = readPose(stage, meta);
  const scene: SceneState = { ...base, ...(cast ?? captureActor(stage, meta, pose)) };
  return { scene, cursorTime: pose.cursorTime, cursorClip: pose.clip };
}

export function scenePackets(scene: SceneState, meta: Meta): Packet[] {
  const clock = scene.timeline;
  const transport: Packet[] = clock ? [
    { cmd: 'setTimeScale', scale: clock.scale },
    { cmd: 'setTourPlaying', playing: clock.tour },
    // Actor overrides below already contain absolute clocks, including each offset.
    { cmd: 'seekTimeline', time_ms: clock.timeMs },
  ] : [];
  return [
    { cmd: 'setCamera', ...scene.camera },
    ...transport,
    { cmd: 'setTransitionConfig', ...scene.transition },
    { cmd: 'setNightBlend', value: scene.night },
    { cmd: 'setRenderStyle', ...scene.style },
    { cmd: 'setSurfelStyle', ...scene.surface },
    { cmd: 'setSecondaryMotion', enabled: scene.secondary,
      breathing_amp: scene.secondary ? 0.35 : 0, sway_amp: scene.secondary ? 0.035 : 0 },
    ...actorPackets(scene, meta),
  ];
}

type BoundActor = ActorState & { actor: string };

function actorPackets(scene: BoundActor, meta: Meta): Packet[] {
  const actor_id = scene.actor;
  if (meta.actorId !== actor_id) throw Error(`Unknown actor · ${actor_id}`);
  const packets: Packet[] = [];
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

export function assertApplied(scene: BoundActor, meta: Meta | null) {
  if (!meta || meta.actorId !== scene.actor || !sameEquipment(scene.equipment, readEquipment(meta)))
    throw Error('Actor or equipment mismatch');
  if (!samePalette(scene.palette ?? [], meta.materialPalette?.overrides ?? [])) throw Error('Material mismatch');
  const params = readOverrides(meta);
  for (const [key, value] of Object.entries(scene.params)) {
    if (!Object.hasOwn(params, key) || Math.fround(params[key]) !== Math.fround(value)) throw Error(`Parameter rejected · ${key}`);
  }
}

type SceneTarget = Pick<VoxletStageHandle, 'setInspectActor' | 'getInspectionMeta' | 'sendPackets' | 'setLayerOverride'>;

/** Apply the same defaults on the live stage, preflight engine and export canvas.
 * No frame or time-zero cue may run between actor writes. */
export function applyScene(stage: SceneTarget, scene: SceneState): Meta {
  const apply = (state: BoundActor) => {
    const meta = stage.getInspectionMeta();
    if (!meta) throw Error('Scene not ready');
    stage.sendPackets(state.actor === scene.actor ? scenePackets(scene, meta) : actorPackets(state, meta));
    for (const [key, edit] of Object.entries(state.layers)) stage.setLayerOverride(state.actor, key, edit);
    assertApplied(state, stage.getInspectionMeta());
    return meta;
  };
  try {
    for (const [actor, state] of Object.entries(scene.actors ?? {})) {
      if (!actor || actor === scene.actor) throw Error(`Invalid actor · ${actor}`);
      stage.setInspectActor(actor);
      apply({ ...state, actor });
    }
  } finally {
    stage.setInspectActor(scene.actor);
  }
  return apply(scene);
}

export function restoreScene(stage: VoxletStageHandle, scene: SceneState) {
  stage.setPixelUpscale(scene.upscale);
  applyScene(stage, scene);
  stage.stepDeterministic(0);
}
