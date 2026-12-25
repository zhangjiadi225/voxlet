import { assetUrl } from '../shared';
import { SHOWROOM_3D_PRESETS, type StudioCameraPreset } from './clipCatalog';

export type StudioAssetCategory = '2d-sprite' | '2.5d-layer' | '3d-voxel';

export interface StudioClip {
  id: string;
  label: string;
  frames: number;
  previewGif: string;
}

export interface StudioAsset {
  id: string;
  label: string;
  category: StudioAssetCategory;
  specBadge: string;
  bundleUrl?: string;
  bundleBytes?: Uint8Array;
  upscale: number;
  actorId: string;
  dayImage: string;
  nightImage: string;
  clips: StudioClip[];
  notice: string;
  voxels?: number;
  occupancyPct?: number;
  resolution?: string;
  vxcKb?: number;
  benchFps?: number;
  defaultPreset?: string;
  cameraPresets?: StudioCameraPreset[];
  isMacroScene?: boolean;
}

export const BUILTIN_ASSETS: StudioAsset[] = [
  {
    id: 'deepseek-whale-stage',
    label: 'deepseek_whale',
    category: '2d-sprite',
    specBadge: '128f (32×4) · 140×160 RGBA8',
    bundleUrl: assetUrl('deepseek-whale-stage.vxc'),
    upscale: 2,
    actorId: 'hero_sprite',
    dayImage: assetUrl('media/deepseek-whale-showcase.png'),
    nightImage: assetUrl('media/deepseek-whale-night.png'),
    clips: [
      { id: 'idle', label: 'idle · 待机呼吸', frames: 32, previewGif: assetUrl('media/deepseek-whale-idle.gif') },
      { id: 'coding', label: 'coding · 敲代码', frames: 32, previewGif: assetUrl('media/deepseek-whale-coding.gif') },
      { id: 'eat_rice', label: 'eat_rice · 炫白米饭', frames: 32, previewGif: assetUrl('media/deepseek-whale-eat-rice.gif') },
      { id: 'pout', label: 'pout · 傲娇转身', frames: 32, previewGif: assetUrl('media/deepseek-whale-pout.gif') },
    ],
    notice: 'CC BY-NC-SA 4.0 · 上善无形 / ZipZipPipe / dsh-pet / aboutme-pets (Non-Commercial)',
    defaultPreset: 'sprite_overview',
  },
];

interface FactoryReportJob {
  id: string;
  kind: string;
  label?: string;
  license?: string;
  check_ok?: boolean;
  vxc_bytes?: number;
  frames?: number;
  active_voxels?: number;
  occupancy_pct?: number;
  resolution?: string;
  fps_p50?: number;
}

export async function loadFactoryAssets(): Promise<StudioAsset[]> {
  try {
    const resp = await fetch(assetUrl('factory/factory-report.json'));
    if (!resp.ok || (resp.headers.get('content-type') ?? '').includes('text/html')) {
      return [];
    }
    const report = (await resp.json()) as { jobs?: FactoryReportJob[] };
    if (!Array.isArray(report.jobs)) return [];
    return report.jobs
      .filter((j) => j.check_ok && j.id !== 'deepseek_whale')
      .map((j) => {
        const isMesh = j.kind === 'mesh';
        const vxcKb = (j.vxc_bytes ?? 0) / 1024;
        const res = j.resolution ?? '';
        return {
          id: `factory-${j.id}`,
          label: j.id,
          category: isMesh ? '3d-voxel' : '2d-sprite',
          specBadge: isMesh
            ? `${(j.active_voxels ?? 0).toLocaleString()} vox · ${res}`
            : `${j.frames ?? 0}f · ${res} RGBA8`,
          bundleUrl: assetUrl(`factory/bundles/${j.id}.vxc`),
          upscale: isMesh ? 1 : 2,
          actorId: isMesh ? 'baked_mesh' : 'hero_sprite',
          defaultPreset: isMesh ? 'surface_overview' : 'sprite_overview',
          dayImage: assetUrl(`factory/qa/${j.id}.png`),
          nightImage: assetUrl(`factory/qa/${j.id}.png`),
          clips: [],
          notice: `${j.license ?? 'Non-Commercial'} · ${j.label ?? j.id} · ${vxcKb.toFixed(1)} KB .vxc`,
          voxels: j.active_voxels,
          occupancyPct: j.occupancy_pct,
          resolution: res,
          vxcKb,
          benchFps: j.fps_p50,
          cameraPresets: isMesh ? SHOWROOM_3D_PRESETS : undefined,
        };
      });
  } catch {
    return [];
  }
}

export function createImportedVxcAsset(
  fileName: string,
  bytes: Uint8Array,
  fallbackAsset: StudioAsset
): StudioAsset {
  return {
    id: `import-${Date.now()}`,
    label: fileName.replace(/\.vxc$/i, ''),
    category: '2d-sprite',
    specBadge: `${(bytes.byteLength / 1024).toFixed(0)} KB · .vxc`,
    bundleBytes: bytes,
    upscale: 1,
    actorId: '*',
    dayImage: fallbackAsset.dayImage,
    nightImage: fallbackAsset.nightImage,
    clips: [],
    notice: `Imported local bundle: ${fileName}`,
  };
}

export function createConvertedAsset(opts: {
  label: string;
  category: StudioAssetCategory;
  specBadge: string;
  bundleBytes?: Uint8Array;
  previewUrl: string;
  notice: string;
  upscale?: number;
  resolution?: string;
}): StudioAsset {
  const isMesh = opts.category === '3d-voxel';
  return {
    id: `converted-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    label: opts.label,
    category: opts.category,
    specBadge: opts.specBadge,
    bundleBytes: opts.bundleBytes,
    upscale: opts.upscale ?? (isMesh ? 1 : 2),
    actorId: isMesh ? 'baked_mesh' : 'hero_sprite',
    dayImage: opts.previewUrl,
    nightImage: opts.previewUrl,
    clips: [],
    notice: opts.notice,
    resolution: opts.resolution,
    vxcKb: opts.bundleBytes ? opts.bundleBytes.byteLength / 1024 : undefined,
    defaultPreset: isMesh ? 'surface_overview' : 'sprite_overview',
    cameraPresets: isMesh ? SHOWROOM_3D_PRESETS : undefined,
  };
}

export function compactAssetSpec(asset: StudioAsset): string {
  if (asset.category === '3d-voxel' && typeof asset.voxels === 'number' && asset.voxels > 0) {
    return `${Math.round(asset.voxels / 1000)}k vox`;
  }
  return asset.specBadge.split('·')[0].trim();
}

export function categoryShort(cat: StudioAssetCategory): string {
  return cat === '3d-voxel' ? '3D' : cat === '2.5d-layer' ? '2.5D' : '2D';
}
