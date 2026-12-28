import type { VoxletAuthorPolicy, VoxletAuthorRequest, VoxletEntitySource } from '@voxlet/web';

export type Artwork = { source: VoxletEntitySource; policy: VoxletAuthorPolicy };
/** Every asset alias has its own pinned source and policy. Several actors can
 * reference the same alias until one of them accepts a local edit. */
export interface Drawing {
  /** Informational only. Reopen always verifies the pinned sources and scene bytes. */
  compilerVersion?: string;
  cast: Extract<VoxletAuthorRequest, { op: 'scene' }>['cast'];
  documents: Record<string, Artwork>;
}

export function hasPixelLayers(drawing?: Drawing) {
  return !!drawing && Object.entries(drawing.cast.assets).every(([id, asset]) => {
    const view = drawing.documents[id]?.source?.representations?.[asset.rep];
    return view?.kind === 'pixels' && !view.live && !!view.layers?.length;
  });
}
