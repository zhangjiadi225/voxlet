import type { VoxletEngineEvent, VoxletObservedFrame, WasmVoxletEngineInstance } from '@voxlet/protocol';
import { atEntry, timeline, validateVoxletSession, type VoxletSessionRecording } from './format.js';
import { dispatch } from './replay.js';
import { prepareReplay } from './session.js';

/** Input time immediately before each entry, followed by the end boundary.
 * The elapsed clock is independent of scene speed, frame drops and pauses. */
export function voxletSessionTimeline(recording: VoxletSessionRecording) {
  return timeline(validateVoxletSession(recording));
}

export function voxletSessionDuration(recording: VoxletSessionRecording) {
  return voxletSessionTimeline(recording).durationMs;
}

/** Absolute integer boundaries on [0, duration), matching the Studio exporter.
 * A recording may still be replayed or scrubbed outside Studio's export range. */
export function voxletSessionFrames(recording: VoxletSessionRecording, fps: number) {
  return voxletFrameTimes(voxletSessionDuration(recording), fps);
}

export function voxletFrameTimes(duration: number, fps: number) {
  if (!Number.isSafeInteger(duration) || duration < 1 || duration > 60_000 ||
      !Number.isSafeInteger(fps) || fps < 1 || fps > 60) {
    throw RangeError('Export requires 1–60000 whole milliseconds and 1–60 fps');
  }
  return Array.from({ length: Math.ceil(duration * fps / 1000) }, (_, i) => {
    const time = Math.floor(i * 1000 / fps);
    return { time, duration: Math.min(duration, Math.floor((i + 1) * 1000 / fps)) - time };
  });
}

/** reset() loads the same bytes and trusted setup on a dedicated renderer.
 * The caller owns its lifetime, including cleanup after errors or cancellation.
 * Seek consumes all inputs at the requested boundary in their original order.
 * Events belong only to recorded steps since the previous seek, or from the
 * beginning after rewind. A synthetic presentation never emits extra events. */
export function createVoxletSessionPlayer(
  reset: () => WasmVoxletEngineInstance, sourceId: string, recording: VoxletSessionRecording,
) {
  const data = validateVoxletSession(recording);
  if (sourceId !== data.sourceId) throw Error('Incompatible session source');
  const { times, durationMs } = timeline(data);
  const open = () => prepareReplay(reset(), sourceId, data, times);
  let session = open();
  let index = 0;
  let sampled = false;
  let previous = -1;
  let last: VoxletObservedFrame | null | undefined;

  function draw(timeMs: number) {
    // If the runtime cannot sample without advancing, this copy is disposable.
    // Never split a recorded simulation step or carry preview trails forward.
    const delta = sampled ? 0 : timeMs - times[index];
    return atEntry(index, timeMs, () => {
      const preview = session.preview(delta);
      if (preview !== undefined) return preview;
      sampled = true;
      return session.step(delta).frame;
    });
  }

  function sample(timeMs: number, redraw: boolean) {
    const events: VoxletEngineEvent[] = [];
    if (timeMs === previous && last !== undefined) {
      session.checkCurrent();
      // A lost surface already consumed the step. Retry only its presentation.
      if (!last || redraw) last = draw(timeMs);
      return { timeMs, frame: structuredClone(last), events };
    }

    const rewind = timeMs < previous;
    if (sampled || rewind) {
      session = open();
      index = 0;
    }
    const since = rewind ? -1 : previous;
    let frame: VoxletObservedFrame | null | undefined;
    while (index < data.entries.length && times[index + 1] <= timeMs) {
      const entry = data.entries[index];
      // Only the last step on this exact boundary can supply the requested
      // picture. Earlier steps still update histories and deliver their events.
      const nextBoundary = times[index + 2] ?? Infinity;
      const present = times[index + 1] === timeMs && nextBoundary > timeMs;
      const result = dispatch(session, entry, times[index], present ? 'present' : 'advance');
      index++;
      if (result && 'frame' in result) {
        frame = result.frame;
        if (times[index] > since) for (const event of result.events) events.push(event);
      } else {
        // An action following a presentation at the same time still needs a draw.
        frame = undefined;
      }
    }

    sampled = false;
    if (timeMs > times[index] || frame === undefined) frame = draw(timeMs);
    previous = timeMs;
    last = frame;
    return { timeMs, frame: structuredClone(last), events };
  }

  /** Request a new submission when copying the same time into another output. */
  function seek(timeMs: number, redraw = false) {
    if (!Number.isFinite(timeMs) || timeMs < 0 || timeMs > durationMs) {
      throw RangeError('Session seek outside recorded duration');
    }
    try {
      return sample(timeMs, redraw);
    } catch (error) {
      // Retain the last delivered event boundary, but discard any partially
      // advanced state. A retry must not repeat events or an unconfirmed edit.
      sampled = true;
      last = undefined;
      throw error;
    }
  }

  return { durationMs, seek };
}
