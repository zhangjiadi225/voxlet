import { invoke, isTauri } from '@tauri-apps/api/core';

type RecordPair = [number, string];
export interface LifeStorage {
  load(profile: string): Promise<RecordPair | null>;
  save(profile: string, base: number, memory: string): Promise<void>;
}

const prefix = 'voxlet.daily.';
export const dailyStore: LifeStorage = isTauri()
  ? {
      load: (profile) => invoke('load_life', { profile }),
      save: (profile, base, memory) => invoke('save_life', { profile, base, memory }),
    }
  : {
      async load(profile) {
        return JSON.parse(localStorage.getItem(prefix + profile) ?? 'null');
      },
      async save(profile, base, memory) {
        const key = prefix + profile;
        const write = () => {
          const current = JSON.parse(localStorage.getItem(key) ?? 'null');
          if ((current?.[0] ?? 0) !== base) throw Error('STALE_LIFE');
          localStorage.setItem(key, JSON.stringify([base + 1, memory]));
        };
        if (navigator.locks) await navigator.locks.request(key, write);
        else write();
      },
    };
