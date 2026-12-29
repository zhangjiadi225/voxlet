import {
  createVoxletController, createVoxletSessionPlayer, editVoxletSession, replayVoxletSession,
  validateVoxletSession, voxletSessionSourceId, type VoxletSessionRecording, type VoxletSessionReplacement,
  type WasmVoxletEngineInstance, type WasmVoxletModule,
} from '@voxlet/web/runtime';
import { RELAY_PREFIX, relaySetup } from '../../../../../packages/web/examples/agent-runtime/setup.mjs';
import { openRenderer, type FrameSize, type Performance } from './performance.ts';

function snapshot(bytes: Uint8Array, recording: VoxletSessionRecording) {
  if (!bytes?.byteLength) throw Error('Missing session source .vxc');
  // Keep the pair together, even if the user switches work while WebGPU opens.
  const data = validateVoxletSession(recording);
  return { bytes: new Uint8Array(bytes), data, relay: data.sourceId.startsWith(RELAY_PREFIX) };
}

/** A recording cannot supply setup commands. The only non-empty setup is the
 * fixed relay recipe, checked against the actor in the decoded source. */
async function bind(
  engine: WasmVoxletEngineInstance, source: ReturnType<typeof snapshot>, signal?: AbortSignal,
) {
  const { bytes, data, relay } = source;
  signal?.throwIfAborted();
  engine.loadVxc(bytes);
  let setup: string[] = [];
  if (relay) {
    const state = createVoxletController(engine).observeActors({ catalog: true });
    if (!state.ok) throw Error(state.reason);
    setup = relaySetup(state.actors);
  }
  const sourceId = (relay ? RELAY_PREFIX : '') + await voxletSessionSourceId(bytes, setup);
  signal?.throwIfAborted();
  if (sourceId !== data.sourceId) throw Error('Session source mismatch · select the matching .vxc');
  let loaded = true;
  return () => {
    signal?.throwIfAborted();
    if (!loaded) engine.loadVxc(bytes);
    loaded = false;
    for (const packet of setup) engine.sendPacket(packet);
    return engine;
  };
}

/** Reopen without playing a frame or touching the editor. The iterator
 * preflights source, cast and bindings. Playback checks actual receipts. */
export async function verifySessionSource(
  mod: WasmVoxletModule, bytes: Uint8Array, recording: VoxletSessionRecording, signal?: AbortSignal,
) {
  signal?.throwIfAborted();
  const source = snapshot(bytes, recording);
  const engine = mod.WasmVoxletEngine.createHeadless?.();
  if (!engine) throw Error('Update Studio WASM to inspect sessions');
  try {
    const reset = await bind(engine, source, signal);
    replayVoxletSession(reset(), source.data.sourceId, source.data);
  } finally {
    engine.free?.();
  }
}

async function openSession(
  mod: WasmVoxletModule, bytes: Uint8Array, recording: VoxletSessionRecording, size: FrameSize, signal: AbortSignal,
) {
  signal.throwIfAborted();
  const source = snapshot(bytes, recording);
  const renderer = await openRenderer(mod, size, source.relay ? 2 : 1, signal, 'stepObserved');
  const close = () => {
    signal.removeEventListener('abort', close);
    renderer.close();
  };
  signal.addEventListener('abort', close, { once: true });
  try {
    const reset = await bind(renderer.engine, source, signal);
    return { renderer, reset, close, data: source.data };
  } catch (error) {
    close();
    throw error;
  }
}

export type SessionPerformance = Performance & ReturnType<typeof createVoxletSessionPlayer>;

/** Own a separate canvas. Never seek the live editor or dispatch its callbacks. */
export async function createSessionPerformance(
  mod: WasmVoxletModule, bytes: Uint8Array, recording: VoxletSessionRecording, size: FrameSize, signal: AbortSignal,
): Promise<SessionPerformance> {
  const { renderer, reset, close, data } = await openSession(mod, bytes, recording, size, signal);
  try {
    const player = createVoxletSessionPlayer(reset, data.sourceId, data);
    const seek: SessionPerformance['seek'] = (time, redraw) => {
      try {
        signal.throwIfAborted();
        if (renderer.closed) throw Error('Session preview closed');
        const sample = player.seek(time, redraw);
        // A missed submission already consumed its events and elapsed time.
        if (!sample.frame) sample.frame = player.seek(time).frame;
        return sample;
      } catch (error) {
        close();
        throw error;
      }
    };
    return {
      canvas: renderer.canvas, close, seek, durationMs: player.durationMs,
      render(time) {
        if (!seek(time, true).frame) {
          close();
          throw Error(`Missing session frame at ${time} ms`);
        }
      },
    };
  } catch (error) {
    close();
    throw error;
  }
}

/** Recompute on the smallest supported surface. Effect commands require a
 * renderer even when no image will be saved. Always retain the input. */
export async function editSessionPerformance(
  mod: WasmVoxletModule, bytes: Uint8Array, recording: VoxletSessionRecording,
  seq: number, replacement: VoxletSessionReplacement, signal: AbortSignal,
) {
  const change = structuredClone(replacement);
  const { reset, close, data } = await openSession(mod, bytes, recording, { width: 16, height: 16 }, signal);
  try {
    return await editVoxletSession(reset(), data.sourceId, data, seq, change, signal);
  } finally {
    close();
  }
}
