import {
  decodeVoxletLiveLayerPick, recordVoxletSession, validVoxletPickPoint, voxletSessionSourceId,
  type VoxletJointSpring, type VoxletLayerInfo, type VoxletSessionEdit, type WasmVoxletModule,
} from '@voxlet/web/runtime';
import { openRenderer, type FrameSize } from '../performance.ts';

export type SessionTap =
  | { kind: 'frame'; actorId: string; part: string; frame: number }
  | { kind: 'spring'; actorId: string; part: string }
  | { kind: 'empty' | 'miss' | 'stale' | 'unavailable' };

/** A clean source has no inspector edits, queued decisions or host callbacks.
 * All writes, including the first presentation, belong to this session. */
export async function createSessionCapture(
  mod: WasmVoxletModule, bytes: Uint8Array, size: FrameSize, signal: AbortSignal,
) {
  signal.throwIfAborted();
  const source = new Uint8Array(bytes);
  const sourceId = await voxletSessionSourceId(source, []);
  const renderer = await openRenderer(mod, size, 1, signal, 'stepObserved');
  const { engine, canvas } = renderer;
  const close = () => {
    signal.removeEventListener('abort', close);
    renderer.close();
  };
  signal.addEventListener('abort', close, { once: true });
  function run<T>(work: () => T): T {
    try {
      signal.throwIfAborted();
      if (renderer.closed) throw Error('Session capture closed');
      return work();
    } catch (error) {
      close();
      throw error;
    }
  }
  const session = run(() => {
    engine.loadVxc(source);
    return recordVoxletSession(engine, sourceId);
  });
  let submitted: { frameId: number; loadGeneration: number; actors: string[] } | undefined;
  function step(dtMs: number) {
    const sample = session.stepObserved(dtMs);
    if (!sample.frame) {
      const retry = session.stepObserved(0);
      sample.events.push(...retry.events);
      sample.frame = retry.frame;
    }
    const f = sample.frame;
    submitted = f && !f.headless && !f.preview
      ? { frameId: f.frameId, loadGeneration: f.loadGeneration, actors: f.actors.map(a => a.id) }
      : undefined;
    return sample;
  }

  // Spring updates replace one actor's whole list. Keep the confirmed origins
  // of its other joints so tapping a second part cannot retrigger the first.
  const springs = new Map<string, VoxletJointSpring[]>();
  function tap(x: number, y: number): SessionTap {
    if (!submitted) return { kind: 'stale' };
    if (!validVoxletPickPoint(x, y)) return { kind: 'miss' };
    if (!engine.pickLiveLayerAtJson || !engine.getLiveLayersJson) return { kind: 'unavailable' };
    const pick = decodeVoxletLiveLayerPick(engine.pickLiveLayerAtJson(x, y));
    if (!pick.ok || pick.frameId !== submitted.frameId || pick.loadGeneration !== submitted.loadGeneration) {
      return { kind: 'stale' };
    }
    if (!pick.hit) return { kind: pick.hasLiveLayers ? 'miss' : 'empty' };
    const { actorId, part, frame } = pick.hit;
    if (!submitted.actors.includes(actorId)) return { kind: 'stale' };
    const layers: VoxletLayerInfo[] = JSON.parse(engine.getLiveLayersJson(actorId));
    const layer = layers.find(l => l.part === part);
    if (!layer || layer.hidden || layer.maskOnly || layer.frame !== frame ||
        !Number.isSafeInteger(layer.frames) || frame >= layer.frames) return { kind: 'stale' };
    const edit: VoxletSessionEdit = layer.frames > 1
      ? { cmd: 'setLayerFrame', part, frame: (frame + 1) % layer.frames }
      : { cmd: 'setActorJointSprings', joints: [
        ...(springs.get(actorId) ?? []).filter(j => j.bone_id !== part),
        { bone_id: part, axis: [0, 0, 1], initial_deg: 8, max_deg: 8, rest_deg: 0,
          frequency_hz: 2.5, damping_ratio: 0.35 },
      ] };
    const result = session.edit(actorId, edit);
    if (!result.ok) throw Error(result.reason);
    step(0);
    if (result.edit.cmd === 'setActorJointSprings') {
      springs.set(actorId, result.edit.joints);
      return { kind: 'spring', actorId, part };
    }
    if (result.edit.cmd !== 'setLayerFrame' || result.edit.frame === null) throw Error('Missing drawing confirmation');
    return { kind: 'frame', actorId, part, frame: result.edit.frame };
  }

  run(() => step(0));
  return {
    canvas, close,
    step: (dtMs: number) => run(() => step(dtMs)),
    tap: (x: number, y: number) => run(() => tap(x, y)),
    finish() {
      const data = run(session.finish);
      close();
      return data;
    },
  };
}

export type SessionCapture = Awaited<ReturnType<typeof createSessionCapture>>;
