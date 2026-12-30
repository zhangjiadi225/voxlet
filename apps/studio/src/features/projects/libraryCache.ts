import { standalonePath } from './bundlePath.ts';
import type { VoxletStoryboardSequence } from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import type { Source } from './sources';

// Holds several recent studies. Never evict the current work or its dependencies
// just to meet this target. Only count reloadable VXC bytes, not edited copies.
export const LIBRARY_BYTES = 16 * 1024 * 1024;

export class LibraryCache {
  readonly downloads = new Map<string, Source>();
  private readonly recent = new Set<string>();

  touch(id: string) {
    this.recent.delete(id);
    this.recent.add(id);
  }

  trim(assets: StudioAsset[], current: string, boards: Iterable<VoxletStoryboardSequence>, limit = LIBRARY_BYTES) {
    const pinned = new Set([current]);
    for (const board of boards) {
      for (const { event } of board.events) {
        if (event.kind === 'cross_form_morph') pinned.add(event.target_bundle_path);
      }
    }
    const sizes = new Map<string, number>();
    for (const a of assets) {
      if (a.study && a.bundleBytes) sizes.set(a.id, a.bundleBytes.byteLength);
      if (pinned.has(a.label) || (a.bundleUrl && (pinned.has(a.bundleUrl) || pinned.has(standalonePath(a.bundleUrl))))) pinned.add(a.id);
    }
    for (const [id, source] of this.downloads) sizes.set(id, source.bytes.byteLength);
    let bytes = 0;
    for (const [id, size] of sizes) {
      bytes += size;
      this.recent.add(id);
    }
    if (sizes.has(current)) this.touch(current);
    const evicted = new Set<string>();
    for (const id of this.recent) {
      if (bytes <= limit) break;
      if (pinned.has(id)) continue;
      this.recent.delete(id);
      bytes -= sizes.get(id) ?? 0;
      if (!this.downloads.delete(id)) evicted.add(id);
    }
    return { bytes, evicted };
  }
}
