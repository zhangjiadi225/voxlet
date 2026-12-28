import type { VoxletStoryboardSequence as Board } from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { parseStoryboard, type SceneState } from '../../playback/index.ts';

export type Source = Pick<StudioAsset, 'id' | 'category' | 'hasParallax' | 'label' | 'notice' | 'upscale' | 'localOnly' | 'drawing'> & {
  bytes: Uint8Array;
};

export interface StudioProject {
  title: string;
  scene: SceneState;
  board: Board;
  primary: Source;
  targets: Source[];
}

export interface LoadedSource {
  id: string;
  bytes: Uint8Array;
  generation?: number;
}

export function sourceOf(asset: StudioAsset, bytes: Uint8Array): Source {
  // Keep editor thumbnails, object URLs and calibration reference images out of the project.
  const { id, category, hasParallax, sourceLabel, label, notice, upscale, localOnly } = asset;
  return { id, category, hasParallax, label: sourceLabel ?? label, notice, upscale, localOnly, bytes, drawing: asset.drawing };
}

// Legacy boards used a registered URL or a label. Resolve them once, never fetch a
// path taken directly from a user's JSON file or assume a duplicate label is unique.
export function resolveAsset(assets: StudioAsset[], key: string) {
  const exact = assets.find(a => a.id === key);
  if (exact) return exact;
  const matches = assets.filter(a => a.bundleUrl === key || a.label === key);
  if (matches.length !== 1) throw Error(`${matches.length ? 'Ambiguous' : 'Missing'} · ${key}`);
  return matches[0];
}

export function mapTargets(board: Board, resolve: (key: string, index: number) => string): Board {
  return {
    ...board, events: board.events.map((item, i) => {
      const event = item.event;
      return event.kind === 'cross_form_morph' ? {
        ...item, event: { ...event, target_bundle_path: resolve(event.target_bundle_path, i) },
      } : item;
    }),
  };
}

export async function readSource(asset: StudioAsset, signal: AbortSignal): Promise<Source> {
  signal.throwIfAborted();
  let bytes = asset.bundleBytes;
  if (!bytes && asset.bundleUrl) {
    const response = await fetch(asset.bundleUrl, { signal });
    if (!response.ok) throw Error(`${asset.label} · HTTP ${response.status}`);
    bytes = new Uint8Array(await response.arrayBuffer());
  }
  if (!bytes?.length) throw Error(`Missing .vxc · ${asset.label}`);
  signal.throwIfAborted();
  return sourceOf(asset, bytes);
}

export async function collectProject(
  title: string, scene: SceneState, primary: Source, board: Board, assets: StudioAsset[], signal: AbortSignal,
  resolve = readSource,
): Promise<StudioProject> {
  const resolved = new Map<string, StudioAsset>();
  const canonical = mapTargets(parseStoryboard(board), (key, i) => {
    try {
      const target = resolveAsset(assets, key);
      if (target.id !== primary.id) resolved.set(target.id, target);
      return target.id;
    } catch (error) {
      throw Error(`#${i + 1} · ${(error as Error).message}`);
    }
  });
  const targets: Source[] = [];
  for (const asset of resolved.values()) targets.push(await resolve(asset, signal));
  signal.throwIfAborted();
  return { title, scene, primary, board: canonical, targets };
}
