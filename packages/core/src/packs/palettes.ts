import type { DualThemePalette, PaletteSlots, ThemeMode } from '../types.js';

export const BUILTIN_PALETTES: Record<string, DualThemePalette> = {
  ink: {
    id: 'ink',
    name: 'Monochrome Ink',
    light: { o: '#111113', b: '#27272a', s: '#18181b', h: '#52525b', a: '#10b981', e: '#f8fafc' },
    dark: { o: '#09090b', b: '#f4f4f5', s: '#a1a1aa', h: '#ffffff', a: '#34d399', e: '#09090b' },
  },
  emerald: {
    id: 'emerald',
    name: 'Cherry Emerald',
    light: { o: '#14532d', b: '#16a34a', s: '#15803d', h: '#86efac', a: '#facc15', e: '#f0fdf4' },
    dark: { o: '#052e16', b: '#4ade80', s: '#16a34a', h: '#dcfce7', a: '#22c55e', e: '#022c22' },
  },
  amber: {
    id: 'amber',
    name: 'Amber Studio',
    light: { o: '#451a03', b: '#d97706', s: '#92400e', h: '#fcd34d', a: '#38bdf8', e: '#fffbeb' },
    dark: { o: '#271204', b: '#fbbf24', s: '#d97706', h: '#fef3c7', a: '#f59e0b', e: '#1c0d02' },
  },
  cobalt: {
    id: 'cobalt',
    name: 'Cobalt Signal',
    light: { o: '#1e3a8a', b: '#2563eb', s: '#1d4ed8', h: '#93c5fd', a: '#34d399', e: '#eff6ff' },
    dark: { o: '#0f172a', b: '#60a5fa', s: '#2563eb', h: '#dbeafe', a: '#3b82f6', e: '#091124' },
  },
  violet: {
    id: 'violet',
    name: 'Ultraviolet',
    light: { o: '#3b0764', b: '#7c3aed', s: '#5b21b6', h: '#c4b5fd', a: '#f472b6', e: '#faf5ff' },
    dark: { o: '#1e1b4b', b: '#a78bfa', s: '#6d28d9', h: '#ede9fe', a: '#f472b6', e: '#09090b' },
  },
};

export function resolvePaletteSlots(
  paletteId: string,
  theme: ThemeMode,
  customPalettes: Record<string, DualThemePalette> = {}
): PaletteSlots {
  const pal = customPalettes[paletteId] ?? BUILTIN_PALETTES[paletteId] ?? BUILTIN_PALETTES.ink;
  return theme === 'dark' ? pal.dark : pal.light;
}
