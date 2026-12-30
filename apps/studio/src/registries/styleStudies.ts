import { assetUrl } from '../shared/assetUrl.ts';
import type { StudioAsset } from './assetRegistry';
import { fourthStorey, glide, jadeSilk, type StudyVariation } from './studyVariations.ts';

// Browsing never selects a style for the current project. A study is an
// independent source with its own actor, action, camera and editable copy.
export const STYLE_INTERESTS = {
  character: ['Characters', '角色'],
  place: ['Places', '场景'],
  object: ['Objects', '物件'],
  motion: ['Motion', '动效'],
} as const;

export type Interest = keyof typeof STYLE_INTERESTS;
export interface StyleStudy {
  id: string;
  category: '2d-sprite' | '3d-voxel';
  keywords?: string;
  title: readonly [string, string];
  caption: readonly [string, string];
  interests: Interest[];
  variation?: StudyVariation;
}

export const STYLE_STUDIES: StyleStudy[] = [
  { id: 'cinematic', category: '2d-sprite', title: ['Cinematic pixel', '电影感像素'], interests: ['place', 'motion'],
    caption: ['Last watch · Lamplight and a wish', '值夜人 · 灯下的心愿'] },
  { id: 'anime', category: '2d-sprite', title: ['Anime pixel', '日系精细像素'], interests: ['character', 'motion'],
    variation: jadeSilk,
    caption: ['Wind courier · Steel and silk', '驭风信使 · 剑锋与绸带'] },
  { id: 'hibit-3d', category: '3d-voxel', title: ['Hi-bit 3D', '高精度立体像素'], interests: ['object', 'motion'],
    keywords: 'COD 梵高 检视动画 画笔',
    caption: ['Paint the midnight · Rifle inspection', '画出星夜 · 画板与枪械检视'] },
  { id: 'isometric', category: '3d-voxel', title: ['Isometric diorama', '等距微缩世界'], interests: ['place', 'object'],
    variation: fourthStorey,
    caption: ['Maple crossing · Across the red bridge', '枫桥渡 · 从灯笼小店到塔楼'] },
  { id: 'particle', category: '3d-voxel', title: ['Particle art', '粒子艺术'], interests: ['motion'],
    variation: glide,
    keywords: '粒子动画 蝴蝶 butterfly',
    caption: ['Flight of light · Spiral, wave and wings', '流光蝶 · 星旋、波浪与振翅'] },
  { id: 'retro', category: '2d-sprite', title: ['Retro pixel', '复古限色像素'], interests: ['character', 'object'],
    caption: ['Beyond the pass · Four colors', '关山之外 · 四色古堡'] },
  { id: 'classic', category: '2d-sprite', title: ['Classic 16-bit', '经典 16 位像素'], interests: ['object', 'motion'],
    caption: ['Gale Express · Over the bay', '疾风号 · 飞越海湾'] },
  { id: 'cozy', category: '2d-sprite', title: ['Cozy pixel', '治愈系像素'], interests: ['place', 'character'],
    caption: ['Rain at the bookshop · A cat asleep', '书店听雨 · 猫的呼吸'] },
  { id: 'illustration', category: '2d-sprite', title: ['Pixel illustration', '像素插画'], interests: ['place'],
    caption: ['Headland at sunset · Sail and terns', '日落海岬 · 帆影与飞鸟'] },
  { id: 'voxel', category: '3d-voxel', title: ['Voxel art', '体素艺术'], interests: ['character', 'object'],
    caption: ['Juniper and the fireflies', '杜松狐与萤火虫'] },
];

export const STYLE_ASSETS = STYLE_STUDIES.map(study => {
  const image = assetUrl(`playground/styles/${study.id}.png`);
  return {
    id: 'style-' + study.id, study, label: study.caption[0], labelZh: study.caption[1],
    category: study.category, specBadge: study.title[0], dayImage: image, nightImage: image,
    frame: [16, 9], upscale: 1, actorId: '*', clips: [], notice: 'MIT',
  } satisfies StudioAsset;
});

// Keep archived studies addressable by existing links and saved projects.
export const activeStudies = STYLE_ASSETS.filter(a => !['voxel', 'isometric', 'particle', 'hibit-3d'].includes(a.study.id));
