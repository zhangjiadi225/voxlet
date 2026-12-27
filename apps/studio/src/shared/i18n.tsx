import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';

export type StudioLang = 'en' | 'zh';

const STORAGE_KEY = 'voxlet_studio_lang';

function resolveInitialLang(): StudioLang {
  if (typeof window === 'undefined') return 'en';
  try {
    const param = new URLSearchParams(window.location.search).get('lang');
    if (param === 'zh' || param === 'en') return param;
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved === 'zh' || saved === 'en') return saved;
  } catch {
    // Ignore storage access errors in restricted frames.
  }
  return 'en';
}

export interface StudioI18nContextValue {
  lang: StudioLang;
  setLang: (lang: StudioLang) => void;
  toggleLang: () => void;
  tr: (en: string, zh: string) => string;
}

const StudioI18nContext = createContext<StudioI18nContextValue>({
  lang: 'en',
  setLang: () => {},
  toggleLang: () => {},
  tr: (en) => en,
});

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [lang, setLangState] = useState<StudioLang>(resolveInitialLang);

  const setLang = useCallback((next: StudioLang) => {
    setLangState(next);
    try {
      window.localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Ignore storage errors.
    }
  }, []);

  const toggleLang = useCallback(() => {
    setLangState((prev) => {
      const next: StudioLang = prev === 'en' ? 'zh' : 'en';
      try {
        window.localStorage.setItem(STORAGE_KEY, next);
      } catch {
        // Ignore storage errors.
      }
      return next;
    });
  }, []);

  useEffect(() => {
    document.documentElement.lang = lang === 'zh' ? 'zh-CN' : 'en';
    document.title =
      lang === 'zh'
        ? 'Voxlet Studio — GPU 像素与体素创作工作台'
        : 'Voxlet Studio — GPU Pixel & Voxel Workstation';
  }, [lang]);

  const tr = useCallback((en: string, zh: string) => (lang === 'zh' ? zh : en), [lang]);

  const value = useMemo<StudioI18nContextValue>(
    () => ({ lang, setLang, toggleLang, tr }),
    [lang, setLang, toggleLang, tr]
  );

  return <StudioI18nContext.Provider value={value}>{children}</StudioI18nContext.Provider>;
};

export function useI18n(): StudioI18nContextValue {
  return useContext(StudioI18nContext);
}

const ASSET_ZH_LABELS: Record<string, string> = {
  'deepseek-whale-stage': 'DeepSeek 鲸鱼娘',
  'factory-claude_pet': 'Claude 桌宠',
  'factory-gemini_pet': 'Gemini 桌宠',
  'factory-qwen_pet': 'Qwen 桌宠',
  'factory-gpt_pet': 'GPT 桌宠',
  'factory-kimi_pet': 'Kimi 桌宠',
  'factory-glm_pet': 'GLM 桌宠',
  'factory-grok_pet': 'Grok 桌宠',
  'factory-nailong_3d': '3D 奶龙 · 空壳粒子',
  'factory-car_concept_3d': '概念超跑 · 空壳粒子',
  'factory-deepseek_whale_3d': '3D 鲸鱼娘 · 动捕粒子',
  'factory-deepseek_chibi_3d': 'Q版大肥鱼 · 16 动作粒子',
  'voxbot-turntable-stage': 'VoxBot 四向 · 旋转立绘',
  'voxbot-3d-stage': 'VoxBot 3D · 换装台',
  'shanhai-jiuwei': '#01 九尾小灵狐',
  'shanhai-bifang': '#02 毕方幼鸟',
  'shanhai-danfeng': '#03 丹穴小凤',
  'shanhai-feiyi': '#04 肥遗小火蛇',
  'shanhai-huodou': '#05 祸斗小火犬',
  'shanhai-yinglong': '#06 云翼小应龙',
  'shanhai-dijiang': '#08 帝江小团子',
  'shanhai-kun': '#12 北海小灵鲲',
  'shanhai-feifei': '#20 朏朏小狸猫',
  'shanhai-baize': '#29 白泽小玉兽',
  'video-particle-compare': '高清视频 · 粒子对比舞台',
};

export function localizeAssetLabel(asset: { id: string; label: string; labelZh?: string }, lang: StudioLang): string {
  return lang === 'zh' ? asset.labelZh ?? ASSET_ZH_LABELS[asset.id] ?? asset.label : asset.label;
}

const CLIP_ZH_LABELS: Record<string, string> = {
  idle: '待机',
  coding: '写代码',
  eat_rice: '干饭',
  pout: '鼓腮',
  violin: '拉小提琴',
  sambadance: '桑巴舞',
  walk: '行走',
  wave: '挥手',
  jump: '跳跃',
  dance: '跳舞',
  survey: '张望',
  run: '奔跑',
  agree: '点头同意',
  headshake: '摇头',
  sad_pose: '委屈低头',
  sneak_pose: '潜行姿态',
  read: '阅读',
  paint: '画画',
  write: '写作',
  water: '浇花',
  swing: '荡秋千',
  fish: '钓鱼',
  pet: '互动抚摸',
  play: '玩耍',
  look: '环顾',
  listen: '倾听',
  contact: '打招呼',
  bench: '长椅休息',
  bench_read: '长椅阅读',
  turntable: '旋转展示',
  stand: '静态姿态',
  thinking: '思考',
  working: '工作中',
  talking: '说话',
  celebrate: '庆祝',
  error: '告警',
  sleep: '休眠',
  hero_idle: '主待机',
  inspect_tilt: '检视倾斜',
};

export function localizeClipFriendly(clipId: string, enFallback: string, lang: StudioLang): string {
  if (lang === 'zh' && CLIP_ZH_LABELS[clipId]) {
    return `${clipId} · ${CLIP_ZH_LABELS[clipId]}`;
  }
  return enFallback;
}

const PRESET_ZH_LABELS: Record<string, string> = {
  surface_overview: '3/4 主视角',
  low_hero: '低机位英雄角',
  side_profile: '正侧面',
  top_down: '正俯视',
  hero_three_quarter: '3/4 主视角',
  front_portrait: '正面特写',
  rear_battery: '背面视角',
  sprite_overview: '正面立绘视角',
};

export function localizePresetLabel(id: string, fallbackEn: string, lang: StudioLang): string {
  if (lang === 'zh' && PRESET_ZH_LABELS[id]) {
    return PRESET_ZH_LABELS[id];
  }
  return fallbackEn;
}

const EQUIPMENT_ZH: Record<string, string> = {
  Head: '头部', 'Right Hand': '右手', Back: '背部', 'Pixel Crown': '像素王冠', 'Cyan Halo': '青色光环',
  'Plasma Blade': '等离子剑', 'Retro Wrench': '复古扳手', 'Twin Jetpack': '双喷气背包', 'Holo Wings': '全息翼',
};

// Translate known display labels only. Imported socket and part IDs stay opaque.
export function localizeEquipment(label: string, lang: StudioLang) {
  return lang === 'zh' && Object.hasOwn(EQUIPMENT_ZH, label) ? EQUIPMENT_ZH[label] : label;
}

export function shortClipLabel(id: string, lang: StudioLang) {
  return lang === 'zh' && Object.hasOwn(CLIP_ZH_LABELS, id) ? CLIP_ZH_LABELS[id] : id;
}
