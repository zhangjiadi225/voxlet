import type { VoxletStoryboardEvent } from '@voxlet/protocol';
import { timeline, validateVoxletSession, type VoxletSessionRecording } from './format.js';

/** Translate only cues with the same meaning on the storyboard clock.
 * Show every issue before using a partial result. Retain the original history
 * for exact replay, including same-time steps and procedural effects. */
export function voxletSessionStoryboard(recording: VoxletSessionRecording, actorIds?: readonly string[]) {
  const data = validateVoxletSession(recording);
  const { times, durationMs } = timeline(data);
  const events: VoxletStoryboardEvent[] = [];
  const issues: { seq: number; timeMs: number; reason: string }[] = [];
  for (const entry of data.entries) {
    const { seq } = entry;
    const timeMs = times[seq];
    const issue = (reason: string) => issues.push({ seq, timeMs, reason });
    if (entry.op === 'step') continue;
    if (entry.op === 'host') {
      issue(`${entry.edit.cmd} requires per-actor layer or spring state`);
    } else if (entry.op === 'effect') {
      issue(`Procedural effect '${entry.command.op}' requires the recorded effect timeline`);
    } else {
      for (const packet of entry.packets) {
        const { actor_id, cmd } = packet;
        if (cmd === 'playActorSequence') issue('A queued action cannot be flattened to one clip');
        else if (cmd !== 'playActorClip' && cmd !== 'setAgentState') issue(`No storyboard equivalent for ${cmd}`);
        else if (actorIds && !actorIds.includes(actor_id)) issue('Runtime-only actor · ' + actor_id);
        else if (!Number.isSafeInteger(timeMs)) issue('A storyboard cue requires whole milliseconds');
        else if (timeMs >= durationMs) issue('A cue at the exclusive end needs a longer storyboard');
        else if (cmd === 'playActorClip') {
          events.push({ time_ms: timeMs, event: { kind: 'play_clip', actor_id, clip_id: packet.clip_id } });
        } else {
          events.push({ time_ms: timeMs, event: { kind: 'agent_state', actor_id, state: packet.state } });
        }
      }
    }
  }
  if (!Number.isSafeInteger(durationMs) || durationMs <= 0) {
    issues.push({ seq: data.count, timeMs: durationMs, reason: 'A storyboard needs a positive whole-ms duration' });
  }
  return { durationMs, events, issues };
}
