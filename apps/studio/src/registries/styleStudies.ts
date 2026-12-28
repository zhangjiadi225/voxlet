import type { VoxletHostPacket, VoxletInspectionMeta } from '@voxlet/web';
import inspection from '../../../../examples/styles/hibit-3d/cast.json' with { type: 'json' };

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
  title: readonly [string, string];
  caption: readonly [string, string];
  interests: Interest[];
}

export const STYLE_STUDIES: StyleStudy[] = [
  { id: 'cinematic', title: ['Cinematic pixel', '电影感像素'], interests: ['place', 'motion'],
    caption: ['Last watch · Lamplight and a wish', '值夜人 · 灯下的心愿'] },
  { id: 'anime', title: ['Anime pixel', '日系精细像素'], interests: ['character', 'motion'],
    caption: ['Wind courier · Steel and silk', '驭风信使 · 剑锋与绸带'] },
  { id: 'hibit-3d', title: ['Hi-bit 3D', '高精度立体像素'], interests: ['object', 'motion'],
    caption: ['Paint the midnight · Rifle inspection', '画出星夜 · 画板与枪械检视'] },
  { id: 'isometric', title: ['Isometric diorama', '等距微缩世界'], interests: ['place', 'object'],
    caption: ['Maple crossing · Across the red bridge', '枫桥渡 · 从灯笼小店到塔楼'] },
  { id: 'particle', title: ['Particle art', '粒子艺术'], interests: ['motion'],
    caption: ['Flight of light · Spiral, wave and wings', '流光蝶 · 星旋、波浪与振翅'] },
  { id: 'retro', title: ['Retro pixel', '复古限色像素'], interests: ['character', 'object'],
    caption: ['Beyond the pass · Four colors', '关山之外 · 四色古堡'] },
  { id: 'classic', title: ['Classic 16-bit', '经典 16 位像素'], interests: ['object', 'motion'],
    caption: ['Gale Express · Over the bay', '疾风号 · 飞越海湾'] },
  { id: 'cozy', title: ['Cozy pixel', '治愈系像素'], interests: ['place', 'character'],
    caption: ['Rain at the bookshop · A cat asleep', '书店听雨 · 猫的呼吸'] },
  { id: 'illustration', title: ['Pixel illustration', '像素插画'], interests: ['place'],
    caption: ['Headland at sunset · Sail and terns', '日落海岬 · 帆影与飞鸟'] },
  { id: 'voxel', title: ['Voxel art', '体素艺术'], interests: ['character', 'object'],
    caption: ['Juniper and the fireflies', '杜松狐与萤火虫'] },
];

// A seek normally belongs to one actor. In this study the painted sky and the
// prop use the same clock. Scrubbing the sky itself still edits just that actor.
export function studyScenerySeek(meta: VoxletInspectionMeta, clip: string, time: number): VoxletHostPacket | undefined {
  if (meta.bundleId !== inspection.id || meta.actorId !== 'subject' || clip !== inspection.actors.subject.action) return;
  const action = inspection.actors.vista.action;
  const sky = meta.actors?.find(actor => actor.id === 'vista');
  if (sky?.clips.some(c => c.id === action)) {
    return { cmd: 'seekActorTimeMs', actor_id: sky.id, clip_id: action, time_ms: time };
  }
}
