import type { VoxletAuthorPolicy, VoxletAuthorRequest, VoxletEntitySource } from '@voxlet/web';

export type Artwork = { source: VoxletEntitySource; policy: VoxletAuthorPolicy };
/** Every asset alias has its own pinned source and policy. Several actors can
 * reference the same alias until one of them accepts a local edit. */
export interface Drawing {
  cast: Extract<VoxletAuthorRequest, { op: 'scene' }>['cast'];
  documents: Record<string, Artwork>;
}
