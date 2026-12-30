import type { VoxletStoryboardEvent, VoxletStoryboardEventKind } from '@voxlet/web';

export const ACTION_DURATION_MS = 680;

type Clip = Extract<VoxletStoryboardEventKind, { kind: 'play_clip' }>;
export type ShatterOrImplode = Extract<VoxletStoryboardEventKind, { kind: 'trigger_shatter' | 'trigger_implode' }>;

/** A blank actor resolves to the current performer, just like an unbound project cue. */
export function actionCues(clips: string[]) {
  const beat = 1400;
  const end = Math.max(1, clips.length) * beat;
  return [
    ...clips.map((clip_id, i) => ({
      time_ms: i * beat, event: { kind: 'play_clip' as const, actor_id: '', clip_id },
    })),
    { time_ms: end, event: { kind: 'trigger_shatter' } },
    { time_ms: end + 3000, event: { kind: 'trigger_implode' } },
  ] satisfies VoxletStoryboardEvent[];
}

export function playActions(
  clips: string[],
  play: (event: Clip) => void,
  effect: (event: ShatterOrImplode) => void,
  finish: () => void,
) {
  const cues = actionCues(clips);
  const timers = cues.map(({ time_ms, event }) => setTimeout(() => {
    if (event.kind === 'play_clip') play(event);
    else effect(event);
  }, time_ms));
  timers.push(setTimeout(finish, cues[cues.length - 1].time_ms + 3000));
  return () => timers.forEach(timer => clearTimeout(timer));
}
