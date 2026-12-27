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
    caption: ['Tide engine · Articulated brass', '潮汐仪 · 双环与伸缩轴'] },
  { id: 'isometric', title: ['Isometric diorama', '等距微缩世界'], interests: ['place', 'object'],
    caption: ['Reed crossing · Growing village', '芦苇渡 · 生长的村庄'] },
  { id: 'particle', title: ['Particle art', '粒子艺术'], interests: ['motion'],
    caption: ['Tidal pulse · Ring, wave and wings', '潮汐脉冲 · 光环、波形与蝶翼'] },
  { id: 'retro', title: ['Retro pixel', '复古限色像素'], interests: ['character', 'object'],
    caption: ['Pocket surveyor · Four colors', '口袋探测器 · 四色明暗'] },
  { id: 'classic', title: ['Classic 16-bit', '经典 16 位像素'], interests: ['object', 'motion'],
    caption: ['Gale express · Readable action', '疾风号 · 飞行与停顿'] },
  { id: 'cozy', title: ['Cozy pixel', '治愈系像素'], interests: ['place', 'character'],
    caption: ['Warm sill · Quiet rhythms', '午后窗台 · 细微的呼吸'] },
  { id: 'illustration', title: ['Pixel illustration', '像素插画'], interests: ['place'],
    caption: ['Headland · Layered color', '守望海岬 · 远近色层'] },
  { id: 'voxel', title: ['Voxel art', '体素艺术'], interests: ['character', 'object'],
    caption: ['Juniper · Articulated blocks', '杜松狐 · 方块与关节'] },
];
