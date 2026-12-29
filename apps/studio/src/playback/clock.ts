import type { VoxletStoryboardEvent } from '@voxlet/web';

// Storyboards and recordings share the same integer frame boundaries.
export { voxletFrameTimes as sampleTimes } from '@voxlet/web/runtime';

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
