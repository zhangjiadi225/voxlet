import { useEffect, useState } from 'react';
import type { VoxletInspectionMeta as Meta, VoxletStoryboardEvent as Cue } from '@voxlet/web';

export type InspectBinding = (key: string | undefined, actor: string, signal: AbortSignal) => Promise<Meta>;

/** Bind the inspector to the source in force immediately before the selected cue. */
export function useCueBinding(
  cues: Cue[], index: number, primary: Meta | null, inspect: InspectBinding,
) {
  const selected = cues[index]?.event;
  const actor = selected && 'actor_id' in selected ? selected.actor_id : '';
  const needsSource = selected && ('actor_id' in selected || selected.kind === 'camera_preset');
  let target: string | undefined;
  if (needsSource) {
    for (let i = index - 1; i >= 0; i--) {
      const cue = cues[i].event;
      if (cue.kind === 'cross_form_morph') { target = cue.target_bundle_path; break; }
    }
  }
  const remote = target !== undefined || (!!actor && actor !== '*' && actor !== primary?.actorId);
  const [result, setResult] = useState<{
    target?: string; actor: string; inspect: InspectBinding; meta?: Meta; error?: string;
  }>();
  useEffect(() => {
    if (!remote) return;
    const controller = new AbortController();
    const { signal } = controller;
    const key = { actor, target, inspect };
    inspect(target, actor, signal).then(meta => {
      if (!signal.aborted) setResult({ ...key, meta });
    }, error => {
      if (!signal.aborted) setResult({ ...key, error: String(error) });
    });
    return () => controller.abort();
  }, [target, actor, remote, inspect]);

  const bound = result?.inspect === inspect && result.actor === actor && result.target === target ? result : null;
  const meta = remote ? bound?.meta ?? null : primary;
  const actors = meta?.actors ?? [];
  const choices = actor === '*' ? actors : actors.filter(a => a.id === (actor || meta?.actorId));
  const clips = choices[0]?.clips.filter(c => choices.every(a => a.clips.some(clip => clip.id === c.id))) ?? [];
  return {
    meta, actors, clips, presets: meta?.cameraPresets ?? [],
    unknownActor: !!meta && !!actor && !choices.length,
    loading: remote && !bound, error: remote ? bound?.error : null,
  };
}
