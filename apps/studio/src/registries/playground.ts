import { STYLE_ASSETS, STYLE_INTERESTS, type StyleStudy } from './styleStudies.ts';
import sources from './playgroundSources.json' with { type: 'json' };
import type { StudioAsset } from './assetRegistry';
import { EFFECTS, SHOWCASE_ITEMS, STUDIO_EXAMPLES, type ShowcaseId, type StudioExample } from './showcaseRegistry.ts';

export const GROUPS = {
  scenes: ['Scenes', '场景'],
  styles: ['Style gallery', '风格画廊'],
  storyboards: ['Storyboards', '分镜案例'],
  live: ['Live demos', '互动演示'],
  characters: ['Characters & models', '角色与模型'],
  studies: ['Rendering studies', '渲染习作'],
  drawings: ['Editable art', '可编辑源稿'],
  video: ['Video compare', '视频对比'],
} as const;
export type Group = keyof typeof GROUPS;
type Names = readonly [string, string];
type Action = { type: 'style'; study: StyleStudy }
  | { type: 'asset'; asset: StudioAsset } | { type: 'demo'; id: ShowcaseId }
  | { type: 'drawing'; source?: string } | { type: 'example'; example: StudioExample };

export interface PlaygroundItem {
  key: string;
  group: Group;
  title: Names;
  caption: Names;
  image: string;
  action: Action;
  tint?: string;
}

interface PreparedAsset {
  id: string;
  group: NonNullable<StudioAsset['group']>;
  en: string;
  zh: string;
  actor: string;
  spec: string;
  pixels?: boolean;
  localOnly: boolean;
  license?: string;
  frame?: [number, number];
  bytes: number;
  preset?: string;
  startClip?: string;
}

type Url = (path: string) => string;

export function preparedAssets(records: PreparedAsset[], url: Url): StudioAsset[] {
  // A locally prepared index can outlive the selection in the registry.
  const selected = records.filter(row => row.group === 'scenes'
    ? sources.scenes.some(([id]) => row.id === id)
    : row.group === 'studies' && sources.studies.some(([, name]) => row.id.startsWith(`study-${name}-`)));
  return selected.map(row => {
    const base = url('playground/' + row.id);
    return {
      id: row.id, label: row.en, labelZh: row.zh, group: row.group,
      category: row.pixels ? '2d-sprite' : '3d-voxel',
      specBadge: row.spec, actorId: row.actor, startClip: row.startClip, clips: [],
      dayImage: base + '.png', nightImage: base + '.night.png',
      bundleUrl: base + '.vxc', upscale: 1, vxcKb: row.bytes / 1024,
      defaultPreset: row.preset, defaultDragMode: row.group === 'studies' && !row.pixels ? 'orbit' : 'pan',
      isMacroScene: row.group === 'scenes', frame: row.frame,
      localOnly: row.localOnly, notice: row.license ?? 'Non-commercial demonstration · Qingming',
    };
  });
}

// Imported files and saved copies stay in Materials. Every action here points
// to the same registered asset, preset, or source used by the editor.
export function playgroundItems(assets: StudioAsset[], url: Url, chinese: (a: StudioAsset) => string,
  airmail: { en: string; zh: string; image: string }, hasPreviews: boolean): PlaygroundItem[] {
  const items: PlaygroundItem[] = [];
  for (const asset of assets) {
    if (!asset.bundleUrl && !asset.videoCompare) continue;
    const title: Names = [asset.label, chinese(asset)];
    const group = asset.group ?? (asset.videoCompare ? 'video' : 'characters');
    items.push({
      group, key: asset.id, title, image: asset.dayImage, action: { type: 'asset', asset },
      caption: [asset.specBadge, asset.specBadge.replace('oriented particles', '定向粒子')
        .replace('surfels', '粒子').replace('surfaces', '粒子资产').replace('Voxel', '体素')],
    });
    if (asset.shanhaiDrawing) items.push({
      group: 'drawings', key: 'source-' + asset.id, title,
      image: hasPreviews ? url('playground/source-' + asset.shanhaiDrawing + '.png') : asset.dayImage,
      action: { type: 'drawing', source: asset.shanhaiDrawing },
      caption: ['Open source · Recolor', '打开源稿 · 局部改色'],
    });
  }
  items.push({
    group: 'drawings', key: 'airmail', image: airmail.image, title: [airmail.en, airmail.zh],
    caption: ['Two characters · Recolor', '双人源稿 · 局部改色'], action: { type: 'drawing' },
  });
  for (const { id, study, dayImage } of STYLE_ASSETS) {
    items.push({
      group: 'styles', key: id, title: study.title, caption: study.caption,
      image: dayImage, action: { type: 'style', study },
    });
  }
  for (const example of STUDIO_EXAMPLES) {
    const fx = EFFECTS.find(f => f.id === example.effect)!;
    const duration = ' · ' + (fx.duration / 1000).toFixed(1) + ' s';
    items.push({
      key: example.effect, group: 'storyboards', title: [example.en, example.zh],
      caption: [fx.en + duration, fx.zh + duration], tint: example.tint ?? fx.color,
      image: url(example.cover ?? 'samples/works/' + example.effect + '.png'),
      action: { type: 'example', example },
    });
  }
  for (const demo of SHOWCASE_ITEMS) {
    const cover = assets.find(a => a.id === demo.cover);
    if (!cover) continue;
    items.push({
      key: demo.id, group: 'live', title: [demo.label, demo.labelZh],
      caption: [demo.title, demo.titleZh], image: demo.id === 'hd2d' ? cover.nightImage : cover.dayImage,
      action: { type: 'demo', id: demo.id },
    });
  }
  items.push({
    key: 'density', group: 'live', title: ['Image to particles', '图片转粒子'],
    image: url('samples/shanhai-jiuwei-sample.png'), caption: ['Pixel Lab · PNG', '像素工坊 · PNG'],
    action: { type: 'demo', id: 'density' },
  }, {
    key: 'mesh', group: 'live', title: ['3D model conversion', '三维模型转换'],
    image: url('media/juniper-day.png'), caption: ['Pixel Lab · GLB', '像素工坊 · GLB'],
    action: { type: 'demo', id: 'mesh' },
  });
  return items;
}

export function filterItems(items: PlaygroundItem[], query: string) {
  if (!query.trim()) return items;
  const terms = query.toLowerCase().trim().split(/\s+/);
  return items.filter(item => {
    const context = item.action.type === 'style'
      ? [...item.action.study.interests.flatMap(i => STYLE_INTERESTS[i]), item.action.study.keywords,
        ...(item.action.study.variation?.label ?? [])].join(' ')
      : item.key === 'bianhe-particles' ? '清明上河图 汴河 Qingming Bian River' : '';
    const text = [item.key, ...GROUPS[item.group], ...item.title, ...item.caption, context].join(' ').toLowerCase();
    return terms.every(term => text.includes(term));
  });
}
