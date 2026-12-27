export type LiveShowcase = 'actions' | 'morph' | 'agent' | 'hd2d';
export type ShowcaseId = LiveShowcase | 'density';

/** Example choices belong to Studio. A look is usable only if every binding resolves. */
export const BOT_LOOKS = [
  { id: 'repair', en: 'Mechanic', zh: '维修师', clip: 'working',
    equipment: { head_top: null, hand_r: 'wrench', back: 'jetpack' } },
  { id: 'guard', en: 'Royal guard', zh: '王城卫士', clip: 'celebrate',
    equipment: { head_top: 'crown', hand_r: 'blade', back: 'wings' } },
  { id: 'pilot', en: 'Night courier', zh: '夜航信使', clip: 'thinking',
    equipment: { head_top: 'halo', hand_r: null, back: 'jetpack' } },
] as const;

/** Editor presets expand to ordinary cues. They own no timer or runtime state. */
export const EFFECTS = [
  { id: 'sparks', en: 'Starburst', zh: '星火绽放', duration: 1200, color: '#ffd151' },
  { id: 'evolve', en: 'Vortex evolution', zh: '旋涡进化', duration: 2400, color: '#41e0ed' },
  { id: 'roles', en: 'Three professions', zh: '三职业变装', duration: 4100, color: '#ff9650' },
  { id: 'orbit', en: 'Twin-star crown', zh: '双星加冕', duration: 2600, color: '#42e6ff' },
  { id: 'fountain', en: 'Firefly fountain', zh: '萤火喷泉', duration: 2500, color: '#74ffbc' },
  { id: 'reform', en: 'Shatter & return', zh: '碎裂重组', duration: 2800, color: '#d9a3ff' },
] as const;
export type EffectId = typeof EFFECTS[number]['id'];

export const EFFECT_TINTS = [
  { color: '#ffb338', en: 'Amber', zh: '琥珀金' },
  { color: '#ff4c87', en: 'Rose', zh: '玫红' },
  { color: '#42e6ff', en: 'Ice', zh: '冰蓝' },
  { color: '#ad80ff', en: 'Lilac', zh: '丁香紫' },
] as const;

/** Source slots are defined by the official VoxBot 3D pack. */
export const BOT_FINISHES = [
  { id: 'ember', en: 'Ember', zh: '熔橘', remap: [[1, 6], [2, 7], [3, 8], [4, 9]] },
  { id: 'graphite', en: 'Graphite', zh: '石墨', remap: [[1, 12], [2, 9], [3, 10], [4, 5]] },
  { id: 'arctic', en: 'Glacier', zh: '冰川', remap: [[2, 11], [3, 12], [6, 13], [7, 14]] },
] satisfies { id: string; en: string; zh: string; remap: [number, number][] }[];

export interface StudioExample {
  effect: EffectId;
  en: string;
  zh: string;
  subject: string;
  target?: string;
  look?: (typeof BOT_LOOKS)[number]['id'];
  finish?: (typeof BOT_FINISHES)[number]['id'];
  tint?: string;
  clip?: string;
}

// Only official bundles prepared by prepare-playground.sh. The gallery and the
// editor expand the same effect definitions, including their timing.
export const STUDIO_EXAMPLES: StudioExample[] = [
  { effect: 'orbit', en: 'Nine tails, two stars', zh: '九尾 · 双星加冕', subject: 'shanhai-jiuwei' },
  { effect: 'roles', en: 'Three jobs, one robot', zh: '熔橘机甲 · 三职业', subject: 'voxbot-3d-stage',
    look: 'repair', finish: 'ember' },
  { effect: 'evolve', en: 'From fox to dragon', zh: '九尾化应龙', subject: 'shanhai-jiuwei', target: 'shanhai-yinglong' },
  { effect: 'reform', en: 'Rise from the ashes', zh: '毕方 · 浴火重生', subject: 'shanhai-bifang', tint: '#ff8a4b' },
  { effect: 'fountain', en: 'A sea of fireflies', zh: '北冥鲲 · 追萤', subject: 'shanhai-kun' },
  { effect: 'sparks', en: 'Fireworks for the guard', zh: '王城卫士 · 花火', subject: 'voxbot-3d-stage',
    look: 'guard', finish: 'graphite', tint: '#ff4c87', clip: 'celebrate' },
];
