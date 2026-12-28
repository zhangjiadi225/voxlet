import type { VoxletEntitySource, VoxletJointTrack, VoxletTrsKey } from '@voxlet/web';
import type { Drawing } from '../../shared/drawing';

// This editor makes an independent copy of the subject. Never silently
// detach another actor from a shared source or drop a frozen check policy.
export function motionInput(drawing?: Drawing) {
  if (!drawing) return;
  const { cast, documents } = drawing;
  if (cast.actors.subject?.asset !== 'base' || !cast.assets.base ||
      Object.values(cast.actors).filter(actor => actor.asset === 'base').length !== 1 ||
      Object.values(documents).some(doc => Object.keys(doc.policy).length)) return;
  const sources = Object.fromEntries(Object.entries(documents).map(([alias, doc]) => [alias, doc.source]));
  if (!channels(sources.base, cast.assets.base.rep).length) return;
  return { sources, cast };
}

export function motionCast(cast: Drawing['cast'], clip: string, changed: boolean) {
  const next = structuredClone(cast);
  next.actors.subject.action = clip;
  // Re-pin only the changed document. Scenery keeps its saved revision.
  if (changed) delete next.assets.base.revision;
  return next;
}

export type Channel = {
  rep: string;
  part: string;
  clip: string;
  local: boolean;
  track: VoxletJointTrack;
};

export function channels(source: VoxletEntitySource, onlyRep?: string): Channel[] {
  const out: Channel[] = [];
  if (source.schema_version !== 5) return out;
  for (const [rep, model] of Object.entries(source.representations)) {
    if ((onlyRep && rep !== onlyRep) || (model.kind !== 'surface' && !('live' in model && model.live))) continue;
    for (const [clip, action] of Object.entries(source.actions ?? {})) {
      const add = (part: string, track: VoxletJointTrack, local: boolean) => {
        if (track.keys.length < 2 || source.parts[part]?.locked?.includes('motion')) return;
        // A local file has no trusted TS shape. Check the values we render
        // before the worker has had a chance to validate the entire source.
        if (!track.keys.every(k => Number.isSafeInteger(k.ms))) return;
        const xyz = (v: number[]) => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite);
        if (track.kind === 'trs' && !track.keys.every(k =>
          xyz(k.translation) && (!k.path || (Array.isArray(k.path.controls) &&
            k.path.controls.length === 2 && k.path.controls.every(xyz))))) return;
        out.push({ rep, clip, part, local, track });
      };
      for (const [part, track] of Object.entries(action.representation_tracks?.[rep] ?? {})) add(part, track, true);
      for (const [part, track] of Object.entries(action.tracks ?? {})) add(part, track, false);
      for (const [part, angles] of Object.entries(action.angles_deg ?? {})) {
        add(part, { kind: 'angle', keys: angles.map((deg, i) => ({ ms: action.beats_ms[i], deg })) }, false);
      }
    }
  }
  return out;
}

export function arc(a: VoxletTrsKey, b: VoxletTrsKey): NonNullable<VoxletTrsKey['path']> {
  const mix = (t: number) => a.translation.map((v, i) => +(v + t * (b.translation[i] - v)).toFixed(4)) as VoxletTrsKey['translation'];
  return { controls: [mix(1 / 3), mix(2 / 3)] };
}

// Keep authored beats and neighbouring tracks intact. Shared angles remain
// shared. A change to a local path belongs to that representation alone.
export function changeTrack(source: VoxletEntitySource, ch: Channel, update: (track: VoxletJointTrack) => void) {
  const { clip, rep, part, local } = ch;
  const action = { ...source.actions![clip] };
  const track = structuredClone(ch.track);
  update(track);
  if (local) {
    action.representation_tracks = {
      ...action.representation_tracks,
      [rep]: { ...action.representation_tracks?.[rep], [part]: track },
    };
  } else {
    if (track.kind !== 'angle') throw Error('Transform needs a local track');
    if (action.angles_deg && Object.hasOwn(action.angles_deg, part)) {
      action.angles_deg = { ...action.angles_deg };
      delete action.angles_deg[part];
    }
    action.tracks = { ...action.tracks, [part]: track };
  }
  return { ...source, actions: { ...source.actions, [clip]: action } };
}

export function retime(track: VoxletJointTrack, start: number, end: number) {
  const duration = track.keys.at(-1)!.ms;
  if (![start, end].every(Number.isSafeInteger) || start < 0 || end > duration || end <= start) return false;
  const ms = track.keys.map(k => start + Math.round((end - start) * k.ms / duration));
  if (ms.some((t, i) => i > 0 && t <= ms[i - 1])) return false;
  track.keys.forEach((k, i) => { k.ms = ms[i]; });
  if (track.kind === 'trs') {
    if (start) track.keys.unshift({ ...track.keys[0], ms: 0 });
    if (end < duration) track.keys.push({ ...track.keys.at(-1)!, ms: duration, ease: undefined, path: undefined });
  } else {
    if (start) track.keys.unshift({ ...track.keys[0], ms: 0 });
    if (end < duration) track.keys.push({ ms: duration, deg: track.keys.at(-1)!.deg });
  }
  return true;
}
