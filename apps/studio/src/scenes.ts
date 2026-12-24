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
}

export const CLIP_FRIENDLY_LABELS: Record<string, string> = {
  idle: '待机呼吸',
  coding: '敲代码',
  eat_rice: '炫白米饭',
  pout: '傲娇转身',
};

export const STUDIO_ASSETS: StudioAsset[] = [
  {
    id: 'deepseek-whale-stage',
    label: 'deepseek_whale',
    category: '2d-sprite',
    specBadge: '128f (32×4) · 140×160 RGBA8',
    bundleUrl: '/deepseek-whale-stage.vxc',
    upscale: 2,
    actorId: 'hero_sprite',
    dayImage: '/media/deepseek-whale-showcase.png',
    nightImage: '/media/deepseek-whale-night.png',
    clips: [
      { id: 'idle', label: 'idle · 待机呼吸', frames: 32, previewGif: '/media/deepseek-whale-idle.gif' },
      { id: 'coding', label: 'coding · 敲代码', frames: 32, previewGif: '/media/deepseek-whale-coding.gif' },
      { id: 'eat_rice', label: 'eat_rice · 炫白米饭', frames: 32, previewGif: '/media/deepseek-whale-eat-rice.gif' },
      { id: 'pout', label: 'pout · 傲娇转身', frames: 32, previewGif: '/media/deepseek-whale-pout.gif' },
    ],
    notice: 'CC BY-NC-SA 4.0 · 上善无形 / ZipZipPipe / dsh-pet / aboutme-pets',
  },
];

export const STUDIO_ASSET: StudioAsset = STUDIO_ASSETS[0];
