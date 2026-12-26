import catalog from './catalog.json';
import { localizeAssetLabel, type StudioLang } from '../shared';
import { BUILTIN_ASSETS, createImportedVxcAsset, type StudioAsset } from './assetRegistry';

export const SOURCE_PATHS = [...catalog.authoring, ...catalog.shanhai.map(({ id }) => `shanhai/${id}`)];

export function sourceLabel(path: string, lang: StudioLang) {
  const names: Record<string, [string, string]> = {
    voxbot: ['VoxBot · 2D + 3D', 'VoxBot · 2D + 3D'],
    inspector: ['Inspector · 2D + 3D', '巡检机器人 · 2D + 3D'],
    flex: ['Flexible joint', '柔性关节'],
    vessel: ['Vessel · Point cloud', '陶壶 · 点云'],
  };
  const sample = BUILTIN_ASSETS.find(a => a.sourcePath === path);
  return names[path]?.[lang === 'zh' ? 1 : 0] ??
    (sample ? localizeAssetLabel(sample.id, sample.label, lang) : path);
}

export const PREVIEW_ID = 'authoring-preview';

export function previewAsset(
  label: string, bytes: Uint8Array, surface: boolean, notice: string, actorId: string, sourcePath?: string
): StudioAsset {
  return {
    ...createImportedVxcAsset(label, bytes),
    label, id: PREVIEW_ID, actorId, sourcePath, notice,
    category: surface ? '3d-voxel' : '2d-sprite',
    defaultDragMode: surface ? 'orbit' : 'pan',
  };
}
