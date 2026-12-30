import { STYLE_INTERESTS } from './styleStudies.ts';
import sources from './playgroundSources.json' with { type: 'json' };
import type { StudioAsset } from './assetRegistry';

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

export function matchesAsset(asset: StudioAsset, query: string, chinese = asset.labelZh) {
  if (!query.trim()) return true;
  const { id, study } = asset;
  const keywords = study ? [...study.title, ...study.interests.flatMap(i => STYLE_INTERESTS[i]),
    study.keywords, ...(study.variation?.label ?? [])]
    : id === 'bianhe-particles' ? ['清明上河图 汴河 Qingming Bian River']
    : id === 'featured-particle' ? ['粒子动画 蝴蝶 butterfly 黑洞']
    : id === 'featured-hibit-3d' ? ['枪 检视 rifle']
    : id.startsWith('featured-qingqiu') || asset.shanhaiDrawing ? ['山海经 Qingqiu Shan Hai']
    : asset.videoCompare ? ['视频对比 video'] : [];
  const text = [id, asset.label, chinese, asset.specBadge, asset.notice, ...keywords].join(' ').toLowerCase();
  return query.toLowerCase().trim().split(/\s+/).every(term => text.includes(term));
}
