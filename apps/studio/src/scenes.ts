export interface PlaygroundClip {
  id: string;
  label: string;
  previewGif: string;
}

export interface PlaygroundPreset {
  id: string;
  label: string;
}

export interface PlaygroundScene {
  id: 'deepseek-whale-stage' | 'qingming-rainbow-bridge' | 'waterside-tavern';
  label: string;
  subtitle: string;
  bundleUrl: string;
  upscale: number;
  actorId?: string;
  statsSummary: string;
  dayImage: string;
  nightImage?: string;
  tourGif?: string;
  clips?: PlaygroundClip[];
  presets?: PlaygroundPreset[];
  notice?: string;
}

export const PLAYGROUND_SCENES: PlaygroundScene[] = [
  {
    id: 'deepseek-whale-stage',
    label: 'DeepSeek 大肥鱼',
    subtitle: '64 帧无损 RGBA8 精灵动画（aboutme-pets / dsh-pet）',
    bundleUrl: '/deepseek-whale-stage.vxc',
    upscale: 1,
    actorId: 'hero_sprite',
    statsSummary: '613 FPS · 0.002 ms CPU · 140×160 RGBA8 × 64',
    dayImage: '/media/deepseek-whale-showcase.png',
    nightImage: '/media/deepseek-whale-night.png',
    clips: [
      { id: 'idle', label: '待机呼吸', previewGif: '/media/deepseek-whale-idle.gif' },
      { id: 'coding', label: '敲代码', previewGif: '/media/deepseek-whale-coding.gif' },
      { id: 'eat_rice', label: '炫白米饭', previewGif: '/media/deepseek-whale-eat-rice.gif' },
      { id: 'pout', label: '傲娇转身', previewGif: '/media/deepseek-whale-pout.gif' },
    ],
    notice: '角色立绘为社区非商用素材（CC BY-NC-SA 4.0），详见 examples/packs/deepseek-whale/NOTICE.md。',
  },
  {
    id: 'qingming-rainbow-bridge',
    label: '清明上河图·虹桥',
    subtitle: '32³ 贪婪网格 + 68 角色 + 水面倒影 + 落桅导演剧本',
    bundleUrl: '/qingming-rainbow-bridge.vxc',
    upscale: 2,
    statsSummary: '292 FPS (68 角色) · 110 FPS (820 角色) · 63.3 KB .vxc',
    dayImage: '/media/qingming-scroll-day.png',
    nightImage: '/media/qingming-scroll-night.png',
    tourGif: '/media/qingming-living-scroll.gif',
    presets: [
      { id: 'rainbow_bridge_climax', label: '汴水虹桥·落桅中心' },
      { id: 'full_scroll_overview', label: '清明上河·长卷全景' },
      { id: 'sunyang_wine_tavern', label: '孙羊正店·彩楼新酒' },
      { id: 'east_willow_towpath', label: '汴堤垂柳·逆水拉纤' },
    ],
  },
  {
    id: 'waterside-tavern',
    label: '临水酒肆',
    subtitle: 'song-bianjing 资产包复用示例（风场旗幡 + 动态角色）',
    bundleUrl: '/waterside-tavern.vxc',
    upscale: 2,
    statsSummary: '4 角色 · 共享 song-bianjing.vxpack',
    dayImage: '/media/waterside-tavern-day.png',
  },
];
