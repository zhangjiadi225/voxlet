import type { VoxletEntitySource, VoxletJointTrack, VoxletTimedAction } from '@voxlet/web';

// Timed keys shadow the legacy column. Treat a beat column as keys only for
// selecting times and values. The compiler owns promotion and local splitting.
export function jointTrack(clip: VoxletTimedAction, rep: string, part: string): VoxletJointTrack | undefined {
  const track = clip.representation_tracks?.[rep]?.[part] ?? clip.tracks?.[part];
  if (track) return track;
  const angles = clip.angles_deg?.[part];
  if (angles) return { kind: 'angle', keys: clip.beats_ms.map((ms, i) => ({ ms, deg: angles[i] })) };
}

// A trace must request explicit times. Include the selected joint's drivers
// without turning off-beat motion keys into drawing indices.
export function motionTimes(source: VoxletEntitySource, rep: string, action: string, part: string) {
  const clip = source.actions?.[action];
  if (!clip) return [0];
  const times = new Set(clip.beats_ms);
  for (let id: string | null | undefined = part; id; id = source.parts[id].parent) {
    const track = clip.representation_tracks?.[rep]?.[id] ?? clip.tracks?.[id];
    for (const key of track?.keys ?? []) times.add(key.ms);
  }
  return [...times].sort((a, b) => a - b);
}
