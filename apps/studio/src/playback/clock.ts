import type { VoxletStoryboardEvent } from '@voxlet/web';

/** Integer boundaries keep sub-frame cues exact despite the simulation's integer-ms clock. */
export function sampleTimes(durationMs: number, fps: number) {
  if (!Number.isInteger(durationMs) || durationMs < 1 || durationMs > 60_000 ||
    !Number.isInteger(fps) || fps < 1 || fps > 60) throw Error('Use 1–60 fps and up to 60 s');
  return Array.from({ length: Math.ceil(durationMs * fps / 1000) }, (_, i) => {
    const time = Math.floor(i * 1000 / fps);
    const end = Math.min(durationMs, Math.floor((i + 1) * 1000 / fps));
    return { time, duration: end - time };
  });
}

export function playbackClock(
  events: VoxletStoryboardEvent[],
  step: (dt: number) => void,
  dispatch: (item: VoxletStoryboardEvent) => void,
) {
  let time = 0;
  let cursor = 0;
  let first = true;
  const advance = (to: number) => {
    // Match authoring playback's longest simulation substep.
    while (time < to) {
      const dt = Math.min(50, to - time);
      step(dt);
      time += dt;
    }
  };
  return (to: number) => {
    if (!Number.isSafeInteger(to) || to < time) throw Error('Replay must start from the beginning');
    if (!first && to === time) return;
    let presented = false;
    while (cursor < events.length && events[cursor].time_ms <= to) {
      const boundary = events[cursor].time_ms;
      advance(boundary);
      do {
        dispatch(events[cursor++]);
      } while (cursor < events.length && events[cursor].time_ms === boundary);
      // Evaluate all same-time changes together and consume a particle request only once.
      step(0);
      presented = true;
    }
    if (first && !presented && to === 0) step(0);
    advance(to);
    first = false;
  };
}
