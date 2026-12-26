import type { Command, Scene, Version } from './session';

type SceneInput = Omit<Scene, 'op' | 'sources'>;

// Pixel visibility needs a drawing. Separation measures the bounds of two surfaces.
export function sceneTemplate(version: Version, rep: string, distance: number, other?: Version['source']): SceneInput {
  const art = version.source.representations[rep];
  const action = Object.keys(version.source.actions ?? {})[0] ?? '__rest';
  const assets: Scene['cast']['assets'] = { model: { directory: 'current', rep, revision: version.revision } };
  let mixed = false;
  if (other) {
    const keys = Object.keys(other.representations);
    const key = keys.find(k => other.representations[k].kind === art.kind) ?? keys[0];
    assets.other = { directory: 'other', rep: key };
    mixed = other.representations[key].kind !== art.kind;
  }
  return {
    cast: {
      id: 'duet', assets,
      actors: {
        left: { asset: 'model', position: [-distance / 2, 0, 0], action },
        right: { asset: other ? 'other' : 'model', position: [distance / 2, 0, 0] },
      },
    },
    inspection: {
      selection: { by: 'id', actor: 'left' }, times_ms: [0, 250, 500],
      probes: mixed ? {} : art.kind === 'pixels'
        ? { visible: { kind: 'visibility', actor: 'left', part: art.layers[0].part } }
        : { gap: { kind: 'separation', first: { actor: 'left' }, second: { actor: 'right' }, margin: 0 } },
    },
  };
}

// Only the template chooses representations and actor bindings. A custom cast
// goes to the compiler unchanged, including revision pins and approval requirements.
export function sceneCommand(version: Version, template: SceneInput, custom: string, other?: Version['source']) {
  const { cast, inspection, perform }: SceneInput = custom ? JSON.parse(custom) : template;
  const refs = Object.values(cast.assets);
  const directories = new Set(refs.map(ref => ref.directory));
  if (other && !directories.has('other')) {
    throw new Error('Reference directory “other” or reset the template. · 请引用目录 other，或还原模板。');
  }
  const sources: Scene['sources'] = { current: version.source };
  if (other) sources.other = other;
  const kinds = new Set(refs.map(ref => sources[ref.directory]?.representations?.[ref.rep]?.kind));
  const message: Command = other
    ? { kind: 'run', request: { op: 'scene', sources, cast, inspection, perform } }
    : { kind: 'step', command: { op: 'scene', revision: version.revision,
        directory: 'current', export: true, cast, inspection, perform } };
  return {
    message, cast, surface: kinds.has('surface'), mixed: kinds.size > 1,
    notice: Array.from(directories, dir => sources[dir]?.license).filter(Boolean).join(' · '),
  };
}
