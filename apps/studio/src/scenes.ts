export type StudioAssetCategory = '2d-sprite' | '2.5d-layer' | '3d-voxel';

export interface StudioCameraPreset {
  id: string;
  label: string;
}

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

export const CLIP_FRIENDLY_LABELS: Record<string, string> = {
  idle: '待机呼吸',
  coding: '敲代码',
  eat_rice: '炫白米饭',
  pout: '傲娇转身',
  violin: '小提琴演奏',
  hero_idle: '悬浮展示',
  turntable: '360° 展台旋转',
  inspect_tilt: '俯仰环绕检视',
};

export const SHOWROOM_3D_PRESETS: StudioCameraPreset[] = [
  { id: 'surface_overview', label: 'Hero 3/4' },
  { id: 'low_hero', label: '低机位' },
  { id: 'side_profile', label: '正侧视' },
  { id: 'top_down', label: '俯视蓝图' },
];

export function assetUrl(path: string): string {
  const rawBase = import.meta.env.BASE_URL || '/';
  const base = rawBase.endsWith('/') ? rawBase : `${rawBase}/`;
  return `${base}${path.replace(/^\/+/, '')}`;
}

export const STUDIO_ASSETS: StudioAsset[] = [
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
    notice: 'CC BY-NC-SA 4.0 · 上善无形 / ZipZipPipe / dsh-pet / aboutme-pets',
    defaultPreset: 'sprite_overview',
  },
];

export const STUDIO_ASSET: StudioAsset = STUDIO_ASSETS[0];
