import { loadStudy } from '../../registries/drawingRegistry';
import type { StudioAsset } from '../../registries/assetRegistry';
import { runSourceJob } from '../recolor/sourceWorker';
import { readSource, sourceOf } from '../projects/sources';
import type { LibraryCache } from '../projects/libraryCache';

export async function loadExhibit(cache: LibraryCache, asset: StudioAsset, signal: AbortSignal) {
  let source = cache.downloads.get(asset.id);
  if (!source) {
    if (asset.study) {
      const { sources, cast } = await loadStudy(asset.study.id);
      signal.throwIfAborted();
      const result = await runSourceJob({ op: 'study', sources, cast }, signal);
      if (result.kind !== 'study') throw Error('Missing scene');
      source = sourceOf(asset, result.bytes);
    } else {
      source = await readSource(asset, signal);
    }
    signal.throwIfAborted();
    cache.downloads.set(asset.id, source);
  }
  cache.trim([], asset.id, []);
  return source;
}
