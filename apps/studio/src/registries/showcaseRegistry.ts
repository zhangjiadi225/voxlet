export const REGALIA = [
  { en: 'Phoenix', zh: '赤金', value: 0 },
  { en: 'Lotus', zh: '碧荷', value: .5 },
  { en: 'Moon', zh: '星月', value: 1 },
] as const;

/** Example choices belong to Studio. A look is usable only if every binding resolves. */
export const COSTUME_LOOKS = [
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

export interface StudioExample {
  id: 'foxfire' | 'tide' | 'lamplight' | 'corona' | 'stardust';
  en: string;
  zh: string;
  duration: number;
  subject: string;
  actor?: string;
  clip?: string;
  target?: string;
}

// These are complete scenes. The independent effects above remain reusable presets.
export const STUDIO_EXAMPLES: StudioExample[] = [
  {
    id: 'foxfire', en: 'A gift of foxfire', zh: '青丘借火', duration: 6800,
    subject: 'featured-qingqiu', actor: 'cub',
  },
  {
    id: 'tide', en: 'Neon current', zh: '夜港逆流', duration: 7200,
    subject: 'featured-isometric', actor: 'koi',
  },
  {
    id: 'lamplight', en: 'The last lantern', zh: '掌灯人', duration: 6600,
    subject: 'featured-anime', clip: 'lantern',
  },
  {
    id: 'corona', en: 'Wings of the eclipse', zh: '蚀日之翼', duration: 9000,
    subject: 'featured-particle', clip: 'lunar',
  },
  {
    id: 'stardust', en: 'Gilded in stardust', zh: '鎏金星夜', duration: 5200,
    subject: 'featured-hibit-3d',
  },
];
