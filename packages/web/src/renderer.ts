import {
  characterToActorRig,
  compileVoxelSource,
  resolveModelSource,
  resolveSpriteMetrics,
  type ActorRigSpec,
  type AnyEffectSpec,
  type CharacterSpec,
  type ClipEffectSpec,
  type EvaluatedFrame,
  type EvaluatedPartFrame,
  type FlexiblePalette,
  type PaletteSlots,
  type RenderMode,
  type RenderStyleOptions,
  type RigPartSpec,
  type SemanticTone,
  type SpriteMetrics,
  type ThemeMode,
  type ViewCamera,
  type VoxelModelSpec,
  type VoxelSource,
} from '@voxlet/core';
import {
  defaultWebRegistry,
  type EffectRenderEnv,
  type RenderPhase,
  type RenderPlugin,
  type WebRenderRegistry,
} from './extensions.js';

export interface SemanticPalette {
  primary: string;
  success: string;
  warning: string;
  info: string;
  error: string;
  accent: string;
  ink: string;
  shadow: string;
  white: string;
  surface: string;
  outline: string;
}

export interface DrawVoxletOptions {
  originX: number;
  originY: number;
  size: number;
  frame: EvaluatedFrame;
  character?: CharacterSpec;
  rig?: ActorRigSpec;
  palette?: PaletteSlots | FlexiblePalette;
  theme?: ThemeMode;
  renderMode?: RenderMode;
  camera?: ViewCamera;
  renderStyle?: RenderStyleOptions;
  explode?: number;
  layerMute?: Partial<Record<'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5', boolean>>;
  showGuides?: boolean;
  reduceMotion?: boolean;
  artTick?: number;
  plugins?: RenderPlugin[];
  effectRegistry?: WebRenderRegistry;
  cacheKey?: string;
}

export interface RenderOptions {
  size: number;
  character?: CharacterSpec;
  rig?: ActorRigSpec;
  palette?: PaletteSlots | FlexiblePalette;
  theme: ThemeMode;
  renderMode: RenderMode;
  frame: EvaluatedFrame;
  camera?: ViewCamera;
  renderStyle?: RenderStyleOptions;
  explode?: number;
  layerMute?: Partial<Record<'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5', boolean>>;
  showGuides?: boolean;
  reduceMotion?: boolean;
  artTick?: number;
  plugins?: RenderPlugin[];
  effectRegistry?: WebRenderRegistry;
  cacheKey?: string;
}

interface BitmapCacheEntry {
  width: number;
  depth: number;
  height: number;
  slices: HTMLCanvasElement[];
  flat?: HTMLCanvasElement;
}

const BITMAP_CACHE_MAX = 64;
const bitmapCache = new Map<string, BitmapCacheEntry>();

let sharedStackBuf: HTMLCanvasElement | null = null;
let sharedOutlineBuf: HTMLCanvasElement | null = null;

function getScratchBuffers(minW: number, minH: number): [HTMLCanvasElement, HTMLCanvasElement] {
  const w = Math.max(1, Math.ceil(minW));
  const h = Math.max(1, Math.ceil(minH));
  if (!sharedStackBuf) sharedStackBuf = document.createElement('canvas');
  if (!sharedOutlineBuf) sharedOutlineBuf = document.createElement('canvas');
  if (sharedStackBuf.width < w || sharedStackBuf.height < h) {
    const nextW = Math.max(sharedStackBuf.width, w);
    const nextH = Math.max(sharedStackBuf.height, h);
    sharedStackBuf.width = nextW;
    sharedStackBuf.height = nextH;
    sharedOutlineBuf.width = nextW;
    sharedOutlineBuf.height = nextH;
  }
  return [sharedStackBuf, sharedOutlineBuf];
}

export function getSemanticPalette(theme: ThemeMode): SemanticPalette {
  const isDark = theme === 'dark';
  return {
    primary: isDark ? '#4ade80' : '#16a34a',
    success: isDark ? '#4ade80' : '#16a34a',
    warning: isDark ? '#fbbf24' : '#d97706',
    info: isDark ? '#60a5fa' : '#2563eb',
    error: isDark ? '#f87171' : '#dc2626',
    accent: isDark ? '#c084fc' : '#7c3aed',
    ink: isDark ? '#f4f4f5' : '#18181b',
    shadow: isDark ? 'rgba(0,0,0,0.62)' : 'rgba(0,0,0,0.18)',
    white: '#ffffff',
    surface: isDark ? '#18181b' : '#ffffff',
    outline: isDark ? '#09090b' : '#18181b',
  };
}

function rgbaToCanvas(bytes: Uint8Array, width: number, height: number): HTMLCanvasElement {
  const c = document.createElement('canvas');
  c.width = width;
  c.height = height;
  const ctx = c.getContext('2d');
  if (ctx) {
    const img = ctx.createImageData(width, height);
    const expected = width * height * 4;
    if (bytes.byteLength >= expected) {
      img.data.set(bytes.subarray(0, expected));
    } else {
      img.data.set(bytes);
    }
    ctx.putImageData(img, 0, 0);
  }
  return c;
}

function computeSourceFingerprint(source: VoxelSource): string {
  if (source.kind === 'ortho-views') {
    return `ortho:${source.views.front.join('')}|${source.views.side.join('')}|${source.views.top.join('')}|${source.views.back.join('')}`;
  }
  if (source.kind === 'indexed-slices') {
    const d = source.dimensions;
    const pKey = Object.entries(source.palette)
      .map(([k, v]) => `${k}=${v}`)
      .join(',');
    return `idx:${d.width}x${d.depth}x${d.height}:${pKey}:${source.slices.map((s) => s.join('')).join('|')}`;
  }
  const d = source.dimensions;
  // Lightweight hash of rgba bytes for cache key
  let hash = 2166136261;
  const step = Math.max(1, Math.floor(source.rgba.byteLength / 256));
  for (let i = 0; i < source.rgba.byteLength; i += step) {
    hash ^= source.rgba[i];
    hash = Math.imul(hash, 16777619);
  }
  return `rgba:${d.width}x${d.depth}x${d.height}:${source.rgba.byteLength}:${hash >>> 0}`;
}

function getModelBitmaps(
  model: VoxelModelSpec,
  frameId: string | undefined,
  palette: FlexiblePalette | undefined,
  depthShading: false | { min: number; max: number } | undefined,
  cacheKeyPrefix?: string
): BitmapCacheEntry | null {
  const source = resolveModelSource(model, frameId);
  if (!source) return null;

  const palKey = palette
    ? Object.entries(palette)
        .map(([k, v]) => `${k}:${v}`)
        .join(',')
    : '';
  const shadeKey =
    depthShading === false
      ? 'noshade'
      : depthShading
        ? `${depthShading.min}-${depthShading.max}`
        : 'defshade';
  const fullKey = `${cacheKeyPrefix ?? model.id}:${frameId ?? model.defaultFrameId ?? 'default'}:${palKey}:${shadeKey}:${computeSourceFingerprint(source)}`;

  if (bitmapCache.has(fullKey)) {
    const hit = bitmapCache.get(fullKey)!;
    bitmapCache.delete(fullKey);
    bitmapCache.set(fullKey, hit);
    return hit;
  }

  const baked = compileVoxelSource(source, {
    palette,
    depthShading,
    cacheKey: fullKey,
  });

  const slices = baked.slicesRgba.map((bytes) => rgbaToCanvas(bytes, baked.width, baked.depth));
  const flat = baked.flatRgba ? rgbaToCanvas(baked.flatRgba, baked.width, baked.height) : undefined;
  const entry: BitmapCacheEntry = {
    width: baked.width,
    depth: baked.depth,
    height: baked.height,
    slices,
    flat,
  };

  if (bitmapCache.size >= BITMAP_CACHE_MAX) {
    const oldest = bitmapCache.keys().next().value;
    if (oldest !== undefined) bitmapCache.delete(oldest);
  }
  bitmapCache.set(fullKey, entry);
  return entry;
}

function resolveToneColor(tone: SemanticTone | undefined, sem: SemanticPalette): string {
  switch (tone) {
    case 'info':
      return sem.info;
    case 'success':
      return sem.success;
    case 'warning':
      return sem.warning;
    case 'error':
      return sem.error;
    case 'accent':
      return sem.accent;
    case 'primary':
    default:
      return sem.primary;
  }
}

function drawViewportGuides(
  ctx: CanvasRenderingContext2D,
  originX: number,
  originY: number,
  effectiveSize: number
): void {
  const metrics = resolveSpriteMetrics(effectiveSize);
  const offsetX = originX - metrics.baseCx;
  const offsetY = originY - metrics.groundY;
  const { bleed, size, groundY, baseCx } = metrics;

  ctx.save();
  ctx.translate(offsetX, offsetY);
  ctx.strokeStyle = 'rgba(148, 163, 184, 0.22)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.rect(bleed, bleed, size, size);
  ctx.stroke();

  ctx.strokeStyle = 'rgba(56, 189, 248, 0.26)';
  ctx.beginPath();
  ctx.moveTo(baseCx - size * 0.45, groundY);
  ctx.lineTo(baseCx + size * 0.45, groundY);
  ctx.moveTo(baseCx, bleed + size * 0.12);
  ctx.lineTo(baseCx, groundY + size * 0.08);
  ctx.stroke();
  ctx.restore();
}

function drawOrbitEffect(
  ctx: CanvasRenderingContext2D,
  frontHalf: boolean,
  eff: Extract<ClipEffectSpec, { type: 'orbits' }>,
  baseCx: number,
  midY: number,
  size: number,
  sem: SemanticPalette,
  allowMotion: boolean,
  elapsedSec: number
): void {
  const count = Math.max(1, eff.count);
  const speed = eff.speed ?? 3.2;
  const rx = size * (eff.radiusRatio ?? 0.58);
  const ry = size * 0.18;
  const orbSize = Math.max(3, Math.round(size * 0.145));
  const color = resolveToneColor(eff.color ?? 'info', sem);

  if (!frontHalf && !allowMotion) {
    ctx.save();
    ctx.strokeStyle = color;
    ctx.globalAlpha = 0.45;
    ctx.lineWidth = Math.max(1.2, size * 0.055);
    ctx.setLineDash([2, 2]);
    ctx.beginPath();
    ctx.ellipse(baseCx, midY, rx, ry, -0.18, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();
  }

  for (let i = 0; i < count; i++) {
    const ang = (allowMotion ? elapsedSec * speed : 0.35) + (Math.PI * 2 * i) / count;
    const depth = Math.sin(ang);
    if (frontHalf ? depth < 0 : depth >= 0) continue;
    const ox = baseCx + Math.cos(ang) * rx;
    const oy = midY + depth * ry - Math.cos(ang) * size * 0.08;
    const s = orbSize * (0.85 + (depth + 1) * 0.15);
    ctx.save();
    ctx.globalAlpha = depth < 0 ? 0.72 : 1;
    ctx.fillStyle = sem.outline;
    ctx.fillRect(
      Math.round(ox - s * 0.5 - 1),
      Math.round(oy - s * 0.5 - 1),
      Math.round(s + 2),
      Math.round(s + 2)
    );
    ctx.fillStyle = i % 2 === 0 ? color : '#38bdf8';
    ctx.fillRect(Math.round(ox - s * 0.5), Math.round(oy - s * 0.5), Math.round(s), Math.round(s));
    ctx.fillStyle = sem.white;
    ctx.fillRect(
      Math.round(ox - s * 0.2),
      Math.round(oy - s * 0.2),
      Math.max(1, Math.round(s * 0.35)),
      Math.max(1, Math.round(s * 0.35))
    );
    ctx.restore();
  }
}

function isBuiltinEffect(eff: AnyEffectSpec): eff is ClipEffectSpec {
  return (
    eff.type === 'orbits' ||
    eff.type === 'radar_arcs' ||
    eff.type === 'progress_arc' ||
    eff.type === 'pulse_ring' ||
    eff.type === 'shockwave' ||
    eff.type === 'code_sparks' ||
    eff.type === 'confetti' ||
    eff.type === 'laser_beam' ||
    eff.type === 'glitch_bars' ||
    eff.type === 'zzz_float' ||
    eff.type === 'badge'
  );
}

function drawBackEffects(
  ctx: CanvasRenderingContext2D,
  frame: EvaluatedFrame,
  localMetrics: SpriteMetrics,
  offsetX: number,
  offsetY: number,
  sem: SemanticPalette,
  allowMotion: boolean,
  env: EffectRenderEnv,
  registry: WebRenderRegistry
): void {
  const baseCx = localMetrics.baseCx + offsetX;
  const midY = localMetrics.midY + offsetY;
  const { size } = localMetrics;
  const elapsedSec = frame.elapsedMs / 1000;
  const lw = Math.max(1.5, size * 0.075);

  frame.effects.forEach((eff) => {
    const custom = registry.getEffect(eff.type, 'back');
    if (custom) {
      custom.draw(ctx, eff, env);
      return;
    }
    if (!isBuiltinEffect(eff)) return;

    if (eff.type === 'radar_arcs') {
      const waves = eff.waves ?? 2;
      const speed = eff.speed ?? 1.15;
      ctx.save();
      ctx.strokeStyle = resolveToneColor(eff.color ?? 'info', sem);
      ctx.lineWidth = lw;
      for (let i = 0; i < waves; i++) {
        const p = allowMotion ? (elapsedSec * speed + i / waves) % 1 : 0.42;
        const r = size * (0.36 + p * 0.38);
        ctx.globalAlpha = allowMotion ? Math.max(0, (1 - p) * 0.85) : 0.65;
        ctx.beginPath();
        ctx.arc(baseCx, midY, r, -0.85, 0.85);
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(baseCx, midY, r, Math.PI - 0.85, Math.PI + 0.85);
        ctx.stroke();
      }
      ctx.restore();
    } else if (eff.type === 'progress_arc') {
      const r = size * 0.56;
      const startAngle = allowMotion ? elapsedSec * (eff.speed ?? 4.4) : -Math.PI * 0.5;
      const sweep = allowMotion ? eff.arcRadians ?? Math.PI * 1.15 : Math.PI * 1.35;
      const col = resolveToneColor(eff.color ?? 'success', sem);
      ctx.save();
      ctx.strokeStyle = col;
      ctx.globalAlpha = 0.22;
      ctx.lineWidth = Math.max(1.2, size * 0.06);
      ctx.beginPath();
      ctx.arc(baseCx, midY, r, 0, Math.PI * 2);
      ctx.stroke();
      ctx.globalAlpha = 0.92;
      ctx.lineWidth = Math.max(1.8, size * 0.09);
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.arc(baseCx, midY, r, startAngle, startAngle + sweep);
      ctx.stroke();
      ctx.restore();
    } else if (eff.type === 'pulse_ring') {
      const p = allowMotion ? (elapsedSec * (eff.speed ?? 1)) % 1 : 0.45;
      ctx.save();
      ctx.strokeStyle = resolveToneColor(eff.color ?? 'warning', sem);
      ctx.lineWidth = lw;
      ctx.globalAlpha = allowMotion ? Math.max(0.18, (1 - p) * 0.88) : 0.72;
      ctx.beginPath();
      ctx.arc(baseCx, midY, size * (0.48 + p * 0.26), 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
    } else if (eff.type === 'shockwave') {
      const dur = eff.durationMs ?? 900;
      const p = allowMotion ? Math.min(1, frame.elapsedMs / dur) : 1;
      ctx.save();
      ctx.strokeStyle = resolveToneColor(eff.color ?? 'success', sem);
      ctx.lineWidth = lw;
      if (allowMotion && p < 1) {
        ctx.globalAlpha = (1 - p) * 0.92;
        ctx.beginPath();
        ctx.arc(baseCx, midY, size * (0.4 + p * 0.42), 0, Math.PI * 2);
        ctx.stroke();
      } else {
        ctx.globalAlpha = 0.52;
        ctx.beginPath();
        ctx.arc(baseCx, midY, size * 0.55, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.restore();
    } else if (eff.type === 'orbits') {
      drawOrbitEffect(ctx, false, eff, baseCx, midY, size, sem, allowMotion, elapsedSec);
    }
  });
}

function drawProp(
  ctx: CanvasRenderingContext2D,
  propType: 'search' | 'code',
  hx: number,
  hy: number,
  unit: number,
  tick: number,
  sem: SemanticPalette
): void {
  const frame = tick % 4;
  if (propType === 'search') {
    const ox = Math.sin(frame * 1.5) * unit * 1.4;
    ctx.fillStyle = sem.outline;
    ctx.fillRect(
      Math.round(hx + ox - unit * 2),
      Math.round(hy - unit * 3),
      Math.ceil(unit * 4.5),
      Math.ceil(unit * 4.5)
    );
    ctx.fillStyle = sem.info;
    ctx.fillRect(
      Math.round(hx + ox - unit * 1.2),
      Math.round(hy - unit * 2.2),
      Math.ceil(unit * 2.8),
      Math.ceil(unit * 2.8)
    );
    ctx.fillStyle = sem.white;
    ctx.fillRect(
      Math.round(hx + ox - unit * 0.8),
      Math.round(hy - unit * 1.8),
      Math.ceil(unit * 1.1),
      Math.ceil(unit * 1.1)
    );
    ctx.fillStyle = sem.outline;
    ctx.fillRect(
      Math.round(hx + ox + unit * 1.8),
      Math.round(hy + unit * 0.8),
      Math.ceil(unit * 1.6),
      Math.ceil(unit * 2.2)
    );
  } else {
    ctx.fillStyle = sem.outline;
    ctx.fillRect(
      Math.round(hx - unit * 2.8),
      Math.round(hy - unit * 3),
      Math.ceil(unit * 5.6),
      Math.ceil(unit * 4.4)
    );
    ctx.fillStyle = '#09090b';
    ctx.fillRect(
      Math.round(hx - unit * 2.1),
      Math.round(hy - unit * 2.3),
      Math.ceil(unit * 4.2),
      Math.ceil(unit * 3)
    );
    ctx.fillStyle = sem.success;
    const w1 = (frame % 2 === 0 ? 2.6 : 1.5) * unit;
    ctx.fillRect(
      Math.round(hx - unit * 1.6),
      Math.round(hy - unit * 1.7),
      Math.ceil(w1),
      Math.ceil(unit * 0.7)
    );
    if (frame !== 3) {
      ctx.fillRect(
        Math.round(hx - unit * 1.6),
        Math.round(hy - unit * 0.5),
        Math.ceil(unit * 1.8),
        Math.ceil(unit * 0.7)
      );
    }
  }
}

function drawBadge(
  ctx: CanvasRenderingContext2D,
  kind: 'dots' | 'alert' | 'check' | 'error',
  metrics: SpriteMetrics,
  offsetX: number,
  offsetY: number,
  sem: SemanticPalette,
  allowMotion: boolean,
  elapsedMs: number,
  artTick: number
): void {
  const { bleed, size, badgeRadius } = metrics;
  const badgeCenterX = metrics.badgeCenterX + offsetX;
  const badgeCenterY = metrics.badgeCenterY + offsetY;

  if (kind === 'dots') {
    const u = Math.max(1, size / 24);
    const w = Math.max(12, Math.round(u * 10.5));
    const h = Math.max(6, Math.round(u * 5.2));
    const x = Math.round(bleed + offsetX + size * 0.74);
    const y = Math.round(bleed + offsetY - size * 0.14);
    ctx.save();
    ctx.fillStyle = sem.surface;
    ctx.beginPath();
    ctx.roundRect(x - 1.5, y - 1.5, w + 3, h + 3, 99);
    ctx.fill();
    ctx.fillStyle = sem.outline;
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, 99);
    ctx.fill();
    const active = allowMotion ? artTick % 3 : -1;
    for (let i = 0; i < 3; i++) {
      const ds = Math.max(1.5, Math.round(u * 1.4));
      const dx = Math.round(x + w * (0.2 + i * 0.26));
      const dy = Math.round(y + h * 0.5 - ds * 0.5 + (i === active ? -u * 0.55 : 0));
      ctx.fillStyle = i === active ? '#60a5fa' : sem.white;
      ctx.fillRect(dx, dy, ds, ds);
    }
    ctx.restore();
    return;
  }

  const fg = kind === 'alert' ? sem.warning : kind === 'check' ? sem.success : sem.error;
  const pulse = kind === 'alert' && allowMotion ? 1 + Math.sin(elapsedMs / 170) * 0.08 : 1;

  ctx.save();
  ctx.translate(badgeCenterX, badgeCenterY);
  ctx.scale(pulse, pulse);

  ctx.fillStyle = sem.surface;
  ctx.beginPath();
  ctx.arc(0, 0, badgeRadius + Math.max(1.5, badgeRadius * 0.26), 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = fg;
  ctx.beginPath();
  ctx.arc(0, 0, badgeRadius, 0, Math.PI * 2);
  ctx.fill();

  ctx.strokeStyle = sem.white;
  ctx.fillStyle = sem.white;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  ctx.lineWidth = Math.max(1.5, badgeRadius * 0.28);

  if (kind === 'alert') {
    ctx.beginPath();
    ctx.moveTo(0, -badgeRadius * 0.44);
    ctx.lineTo(0, badgeRadius * 0.1);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(0, badgeRadius * 0.4, Math.max(0.9, badgeRadius * 0.14), 0, Math.PI * 2);
    ctx.fill();
  } else if (kind === 'check') {
    ctx.beginPath();
    ctx.moveTo(-badgeRadius * 0.4, badgeRadius * 0.02);
    ctx.lineTo(-badgeRadius * 0.1, badgeRadius * 0.34);
    ctx.lineTo(badgeRadius * 0.42, -badgeRadius * 0.3);
    ctx.stroke();
  } else {
    const d = badgeRadius * 0.33;
    ctx.beginPath();
    ctx.moveTo(-d, -d);
    ctx.lineTo(d, d);
    ctx.moveTo(d, -d);
    ctx.lineTo(-d, d);
    ctx.stroke();
  }
  ctx.restore();
}

function drawForegroundFx(
  ctx: CanvasRenderingContext2D,
  frame: EvaluatedFrame,
  metrics: SpriteMetrics,
  offsetX: number,
  offsetY: number,
  sem: SemanticPalette,
  allowMotion: boolean,
  artTick: number,
  showL0: boolean,
  showL4: boolean,
  showL5: boolean,
  env: EffectRenderEnv,
  registry: WebRenderRegistry
): void {
  const { bleed, size, unit, lod } = metrics;
  const baseCx = metrics.baseCx + offsetX;
  const midY = metrics.midY + offsetY;
  const absBleedX = bleed + offsetX;
  const absBleedY = bleed + offsetY;
  const elapsedSec = frame.elapsedMs / 1000;

  frame.effects.forEach((eff) => {
    const custom = registry.getEffect(eff.type, 'front');
    if (custom) {
      if (showL5) custom.draw(ctx, eff, env);
      return;
    }
    if (!isBuiltinEffect(eff)) return;

    if (eff.type === 'orbits' && showL0 && lod !== 'micro') {
      drawOrbitEffect(ctx, true, eff, baseCx, midY, size, sem, allowMotion, elapsedSec);
    } else if (eff.type === 'badge' && showL4) {
      if (eff.kind !== 'dots' || lod !== 'micro') {
        drawBadge(ctx, eff.kind, metrics, offsetX, offsetY, sem, allowMotion, frame.elapsedMs, artTick);
      }
    } else if (eff.type === 'code_sparks' && showL5 && allowMotion) {
      const count = eff.count ?? 4;
      const ps = Math.max(2, Math.round(size * 0.095));
      const col = resolveToneColor(eff.color ?? 'success', sem);
      for (let i = 0; i < count; i++) {
        const life = (elapsedSec * 1.9 + i / count) % 1;
        const spread =
          ((i % 2 === 0 ? -1 : 1) * (0.14 + (i % 3) * 0.11) +
            Math.sin(i * 4.1 + life * 6) * 0.08) *
          size;
        const sx = baseCx + spread * (0.5 + life * 0.7);
        const sy = absBleedY + size * 0.14 - size * (0.04 + life * 0.42);
        ctx.save();
        ctx.globalAlpha = Math.max(0, (1 - life) * 0.95);
        ctx.fillStyle = i % 2 === 0 ? col : '#a7f3d0';
        ctx.fillRect(Math.round(sx - ps * 0.5), Math.round(sy - ps * 0.5), ps, ps);
        ctx.restore();
      }
    } else if (eff.type === 'confetti' && showL5 && allowMotion) {
      const count = eff.count ?? 12;
      const ps = Math.max(2, Math.round(unit * 1.15));
      const colors = [sem.success, sem.warning, sem.info, '#f472b6'];
      const age = Math.min(1, (frame.elapsedMs % 1400) / 950);
      if (age < 1) {
        for (let i = 0; i < count; i++) {
          const ang = (Math.PI * 2 * i) / count + ((i % 3) - 1) * 0.25;
          const speed = size * (0.45 + (i % 3) * 0.18);
          const px = baseCx + Math.cos(ang) * speed * age;
          const py =
            absBleedY +
            size * 0.36 +
            (Math.sin(ang) * speed * 0.8 - size * 0.35) * age +
            size * 0.36 * age * age;
          ctx.save();
          ctx.globalAlpha = Math.max(0, 1 - age);
          ctx.fillStyle = colors[i % colors.length];
          ctx.fillRect(Math.round(px - ps * 0.5), Math.round(py - ps * 0.5), ps, ps);
          ctx.restore();
        }
      }
    } else if (eff.type === 'laser_beam' && showL5) {
      const fromT = eff.fromT ?? 0.28;
      const toT = eff.toT ?? 0.78;
      const active = !allowMotion || (frame.clipProgress >= fromT && frame.clipProgress <= toT);
      if (active) {
        const beamLen = size * 0.75;
        const eyeY = absBleedY + size * 0.45 + frame.pose.dy * metrics.scaleUnit;
        const leftX = baseCx - unit * 2.2;
        const rightX = baseCx + unit * 2.2;
        ctx.save();
        ctx.strokeStyle = resolveToneColor(eff.color ?? 'error', sem);
        ctx.lineWidth = Math.max(2, unit * 1.3);
        ctx.lineCap = 'round';
        ctx.globalAlpha = 0.88;
        ctx.beginPath();
        ctx.moveTo(leftX, eyeY);
        ctx.lineTo(leftX - beamLen * 0.22, eyeY + beamLen * 0.45);
        ctx.moveTo(rightX, eyeY);
        ctx.lineTo(rightX + beamLen * 0.22, eyeY + beamLen * 0.45);
        ctx.stroke();

        ctx.strokeStyle = '#ffffff';
        ctx.lineWidth = Math.max(1, unit * 0.5);
        ctx.beginPath();
        ctx.moveTo(leftX, eyeY);
        ctx.lineTo(leftX - beamLen * 0.22, eyeY + beamLen * 0.45);
        ctx.moveTo(rightX, eyeY);
        ctx.lineTo(rightX + beamLen * 0.22, eyeY + beamLen * 0.45);
        ctx.stroke();
        ctx.restore();
      }
    } else if (eff.type === 'glitch_bars' && showL5 && allowMotion) {
      const tick = Math.floor(frame.elapsedMs / 80);
      ctx.save();
      for (let i = 0; i < 3; i++) {
        const offset = Math.sin(tick * 7.3 + i * 3.1) * size * 0.25;
        const y = absBleedY + size * (0.22 + ((tick * 17 + i * 29) % 60) / 100);
        ctx.fillStyle = i === 0 ? '#22d3ee' : i === 1 ? '#f43f5e' : '#a855f7';
        ctx.globalAlpha = 0.72;
        ctx.fillRect(
          Math.round(baseCx - size * 0.4 + offset),
          Math.round(y),
          Math.round(size * 0.8),
          Math.max(2, Math.round(unit))
        );
      }
      ctx.restore();
    } else if (eff.type === 'zzz_float' && showL5) {
      const p = allowMotion ? (elapsedSec * 0.55) % 1 : 0.4;
      ctx.save();
      ctx.fillStyle = sem.accent;
      ctx.font = `700 ${Math.max(8, Math.round(size * 0.22))}px ui-monospace, monospace`;
      ctx.globalAlpha = allowMotion ? Math.sin(p * Math.PI) : 0.85;
      ctx.fillText(
        'Z',
        Math.round(absBleedX + size * (0.82 + p * 0.14)),
        Math.round(absBleedY + size * (0.22 - p * 0.28))
      );
      ctx.restore();
    }
  });
}

function drawBitmapStack(
  sctx: CanvasRenderingContext2D,
  bitmaps: BitmapCacheEntry,
  centerX: number,
  centerY: number,
  effectiveSize: number,
  refDim: number,
  yaw: number,
  stretchZ: number,
  explode: number,
  opacity: number,
  isStack: boolean,
  lod: SpriteMetrics['lod'],
  camera: Required<ViewCamera>,
  renderStyle: RenderStyleOptions
): number {
  const maxDim = Math.max(1, refDim);
  const voxelUnit = (effectiveSize * 0.84) / maxDim;
  const spriteW = bitmaps.width * voxelUnit * (15.8 / 16);
  const spriteD = bitmaps.depth * voxelUnit * (15.8 / 16);
  let topSurfaceY = centerY - bitmaps.height * voxelUnit * 0.45;

  sctx.save();
  if (opacity < 1) sctx.globalAlpha *= opacity;

  if (!isStack && bitmaps.flat) {
    const flatW = bitmaps.width * voxelUnit * (15.6 / 16);
    const flatH = bitmaps.height * voxelUnit * (15.6 / 16);
    sctx.translate(centerX, centerY);
    sctx.drawImage(bitmaps.flat, -flatW * 0.5, -flatH * 0.5, flatW, flatH);
    topSurfaceY = centerY - flatH * 0.45;
    sctx.restore();
    return topSurfaceY;
  }

  const h = bitmaps.height;
  const step = lod === 'standard' && h >= 16 ? 2 : 1;
  const defaultSub = explode > 0.04 ? 1 : 2;
  const subSteps = Math.max(1, Math.min(4, renderStyle.subSliceSteps ?? defaultSub));
  const baseSlicePitch = (effectiveSize / 29) * (16 / maxDim);
  const sliceStepPx =
    baseSlicePitch * stretchZ * (1 + explode * 2.1) * camera.sliceSpacing;
  const startY = centerY + ((h - 1) * 0.5) * sliceStepPx * 0.44;

  for (let z = 0; z < h; z += step) {
    const sliceBmp = bitmaps.slices[z];
    if (!sliceBmp) continue;
    for (let sub = 0; sub < subSteps; sub++) {
      const fracZ = z + (sub / subSteps) * step;
      const sliceY = startY - fracZ * sliceStepPx;
      sctx.save();
      sctx.translate(centerX, sliceY);
      sctx.scale(1, camera.pitchScale);
      sctx.rotate(yaw);
      sctx.drawImage(sliceBmp, -spriteW * 0.5, -spriteD * 0.5, spriteW, spriteD);
      sctx.restore();
      topSurfaceY = sliceY - spriteD * 0.32;
    }
  }

  sctx.restore();
  return topSurfaceY;
}

function runPlugins(
  plugins: RenderPlugin[],
  phase: RenderPhase,
  context: Parameters<RenderPlugin['render']>[0]
): void {
  for (const plugin of plugins) {
    if (plugin.phase === phase) {
      plugin.render(context);
    }
  }
}

export function drawVoxlet(ctx: CanvasRenderingContext2D, opts: DrawVoxletOptions): void {
  const {
    originX,
    originY,
    size,
    character,
    rig: rigProp,
    palette: paletteProp,
    theme = 'dark',
    renderMode = 'stack',
    frame,
    explode: explodeProp = 0,
    layerMute = {},
    showGuides = false,
    reduceMotion = false,
    artTick = 0,
    plugins: extraPlugins = [],
    effectRegistry = defaultWebRegistry,
    cacheKey,
  } = opts;

  const camera: Required<ViewCamera> = {
    yaw: opts.camera?.yaw ?? 0,
    pitchScale: opts.camera?.pitchScale ?? 0.68,
    sliceSpacing: opts.camera?.sliceSpacing ?? 1,
    zoom: opts.camera?.zoom ?? 1,
    roll: opts.camera?.roll ?? 0,
  };
  const renderStyle: RenderStyleOptions = opts.renderStyle ?? {};
  const effectiveSize = Math.max(16, size * camera.zoom);
  const metrics = resolveSpriteMetrics(effectiveSize);
  const { bleed, canvasSize, scaleUnit, unit, baseCx, baseCy, groundY, lod } = metrics;
  const offsetX = originX - baseCx;
  const offsetY = originY - groundY;

  const sem = getSemanticPalette(theme);
  const allowMotion = !reduceMotion;
  const showLayer = (layer: 'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5'): boolean => {
    if (layerMute[layer]) return false;
    if (lod === 'micro' && (layer === 'L0' || layer === 'L2' || layer === 'L3' || layer === 'L5')) {
      return false;
    }
    return true;
  };

  const resolvedPalette: FlexiblePalette | undefined = paletteProp
    ? { ...paletteProp }
    : undefined;

  const effectiveRig: ActorRigSpec =
    rigProp ??
    (character
      ? characterToActorRig(character, resolvedPalette)
      : { id: 'empty-rig' });

  const combinedPlugins = [...effectRegistry.listPlugins(), ...extraPlugins];
  const pluginCtx = {
    ctx,
    originX,
    originY,
    size: effectiveSize,
    frame,
    camera,
    metrics,
    sem,
  };
  const effectEnv: EffectRenderEnv = {
    metrics,
    sem,
    allowMotion,
    artTick,
    originX,
    originY,
    camera,
    frame,
  };

  if (showGuides) {
    drawViewportGuides(ctx, originX, originY, effectiveSize);
  }

  const curCx = originX + frame.pose.dx * scaleUnit;
  const curGroundY = originY + frame.pose.dy * scaleUnit;

  // L0: Floor shadow, semantic aura & back rings/orbits
  if (showLayer('L0') && renderStyle.shadow !== false) {
    const toneColor =
      frame.clipId === 'idle' ? null : resolveToneColor(frame.semanticColor, sem);
    if (toneColor && character) {
      ctx.save();
      ctx.globalAlpha = allowMotion ? 0.24 + Math.sin(frame.elapsedMs / 240) * 0.1 : 0.28;
      ctx.fillStyle = toneColor;
      ctx.beginPath();
      ctx.ellipse(curCx, originY + 1, effectiveSize * 0.34, effectiveSize * 0.1, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }

    const shadowColor =
      typeof renderStyle.shadow === 'object' ? renderStyle.shadow.color : sem.shadow;
    const shadowAlphaMul =
      typeof renderStyle.shadow === 'object' && renderStyle.shadow.opacity !== undefined
        ? renderStyle.shadow.opacity
        : 1;

    ctx.save();
    ctx.globalAlpha = frame.shadowOpacity * shadowAlphaMul;
    ctx.fillStyle = shadowColor;
    ctx.beginPath();
    ctx.ellipse(
      curCx,
      originY + 1,
      effectiveSize * 0.28 * frame.shadowScale,
      effectiveSize * 0.075 * frame.shadowScale,
      0,
      0,
      Math.PI * 2
    );
    ctx.fill();
    ctx.restore();

    if (lod !== 'micro') {
      drawBackEffects(ctx, frame, metrics, offsetX, offsetY, sem, allowMotion, effectEnv, effectRegistry);
    }
  } else if (showLayer('L0') && lod !== 'micro') {
    drawBackEffects(ctx, frame, metrics, offsetX, offsetY, sem, allowMotion, effectEnv, effectRegistry);
  }

  runPlugins(combinedPlugins, 'before-body', pluginCtx);

  const rootOpacity = frame.opacity ?? 1;
  const rootExplode = Math.max(explodeProp, frame.explode ?? 0);

  // Ground-pivoted transform unifying L1 (voxel body/parts) + L2 (expressions) + L3 (props)
  ctx.save();
  if (rootOpacity < 1) ctx.globalAlpha *= rootOpacity;
  ctx.translate(curCx, curGroundY);
  ctx.rotate(frame.pose.tilt + camera.roll);
  ctx.scale(frame.pose.scaleX, frame.pose.scaleY);
  ctx.translate(-baseCx, -groundY);

  let topSurfaceY = baseCy - unit * 7.5;

  if (showLayer('L1')) {
    const skeletonShapes: Array<{ pts: Array<[number, number]>; isLimb: boolean }> = [];
    const isStack = renderMode === 'stack' && lod !== 'micro';
    const dpr = Math.min(typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1, 3);
    const hasParts = Boolean(frame.parts && frame.parts.length > 0);
    // Use generous scratch margin when exploded or multi-part so parts don't clip
    const extraPad = rootExplode > 0.05 || hasParts ? Math.round(effectiveSize * 0.52) : 0;
    const bufCanvasSize = canvasSize + extraPad * 2;
    const targetW = Math.round(bufCanvasSize * dpr);
    const targetH = Math.round(bufCanvasSize * dpr);

    const [stackBuf, outlineBuf] = getScratchBuffers(targetW, targetH);
    const sctx = stackBuf.getContext('2d')!;
    sctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    sctx.clearRect(0, 0, bufCanvasSize, bufCanvasSize);
    sctx.imageSmoothingEnabled = false;

    const bufCx = baseCx + extraPad;
    const bufCy = baseCy + extraPad;

    if (hasParts && frame.parts) {
      // Multi-part world-Z interleaved depth-sorted rendering anchored at anatomical joint pivots
      const partsWithBmp: Array<{
        part: EvaluatedPartFrame;
        bmp: BitmapCacheEntry;
        viewX: number;
        viewY: number;
        relX: number;
        relY: number;
        partZ: number;
        pivotX: number;
        pivotY: number;
        pivotZ: number;
      }> = [];

      const rigPartsList = effectiveRig.parts ?? [];
      const restPartMap = new Map<string, RigPartSpec>(rigPartsList.map((p) => [p.id, p]));
      const restPosMap = new Map<string, { x: number; y: number; z: number }>();
      const restVisiting = new Set<string>();
      const resolveRestPos = (p: RigPartSpec): { x: number; y: number; z: number } => {
        const cached = restPosMap.get(p.id);
        if (cached) return cached;
        if (restVisiting.has(p.id)) return { ...p.offset };
        restVisiting.add(p.id);
        const parentPos =
          p.parentId && restPartMap.has(p.parentId)
            ? resolveRestPos(restPartMap.get(p.parentId)!)
            : { x: 0, y: 0, z: 0 };
        restVisiting.delete(p.id);
        const out = {
          x: parentPos.x + p.offset.x,
          y: parentPos.y + p.offset.y,
          z: parentPos.z + p.offset.z,
        };
        restPosMap.set(p.id, out);
        return out;
      };

      let minWorldZ = 0;
      let maxWorldZ = 16;
      let rigMaxHoriz = 16;

      for (const part of frame.parts) {
        if (part.worldTransform.opacity <= 0.005) continue;
        const bmp = getModelBitmaps(
          part.model,
          part.frameId,
          resolvedPalette,
          renderStyle.depthShading,
          cacheKey ? `${cacheKey}:${part.partId}` : part.model.id
        );
        if (!bmp) continue;

        const pivot = part.model.pivot;
        const pivotX = pivot?.x ?? 0.5;
        const pivotY = pivot?.y ?? 0.5;
        const pivotZ = pivot?.z ?? 0;

        const relX = part.worldTransform.x - frame.pose.dx;
        const relY = part.worldTransform.y;
        const partZ = part.worldTransform.z + frame.pose.dy;
        const cosC = Math.cos(camera.yaw);
        const sinC = Math.sin(camera.yaw);
        const viewX = relX * cosC - relY * sinC;
        const viewY = relX * sinC + relY * cosC;

        const restPart = restPartMap.get(part.partId);
        const restPos = restPart ? resolveRestPos(restPart) : { x: relX, y: relY, z: partZ };
        const restBottomZ = restPos.z - pivotZ * bmp.height;
        const restTopZ = restBottomZ + bmp.height;
        const restCenterX = restPos.x + (0.5 - pivotX) * bmp.width;
        const restCenterY = restPos.y + (0.5 - pivotY) * bmp.depth;

        minWorldZ = Math.min(minWorldZ, restBottomZ);
        maxWorldZ = Math.max(maxWorldZ, restTopZ);
        rigMaxHoriz = Math.max(
          rigMaxHoriz,
          bmp.width + Math.abs(restCenterX) * 2,
          bmp.depth + Math.abs(restCenterY) * 2
        );
        if (restPart?.limb) {
          const endX = restPos.x + restPart.limb.restTarget.x;
          const endY = restPos.y + restPart.limb.restTarget.y;
          const endZ = restPos.z + restPart.limb.restTarget.z;
          minWorldZ = Math.min(minWorldZ, restPos.z, endZ);
          maxWorldZ = Math.max(maxWorldZ, restPos.z, endZ);
          rigMaxHoriz = Math.max(
            rigMaxHoriz,
            bmp.width + Math.abs(endX) * 2,
            bmp.depth + Math.abs(endY) * 2
          );
        }

        partsWithBmp.push({
          part,
          bmp,
          viewX,
          viewY,
          relX,
          relY,
          partZ,
          pivotX,
          pivotY,
          pivotZ,
        });
      }

      if (partsWithBmp.length > 0) {
        const rigSpanZ = Math.max(16, maxWorldZ - minWorldZ);
        const refDim = Math.max(rigSpanZ, rigMaxHoriz * 0.92);
        const voxelUnit = (effectiveSize * 0.92) / refDim;
        const clampedPitch = Math.max(0.05, Math.min(0.99, camera.pitchScale));
        const baseSlicePitch = voxelUnit * Math.sqrt(Math.max(0.08, 1 - clampedPitch * clampedPitch));
        const baseZ0Y = groundY + extraPad - baseSlicePitch * 1.0;

        if (!isStack) {
          const sortedFlat = [...partsWithBmp].sort((a, b) => {
            const aPartYaw = a.part.worldTransform.yaw + camera.yaw;
            const bPartYaw = b.part.worldTransform.yaw + camera.yaw;
            const aViewY =
              a.viewY +
              (0.5 - a.pivotX) * a.bmp.width * Math.sin(aPartYaw) +
              (0.5 - a.pivotY) * a.bmp.depth * Math.cos(aPartYaw);
            const bViewY =
              b.viewY +
              (0.5 - b.pivotX) * b.bmp.width * Math.sin(bPartYaw) +
              (0.5 - b.pivotY) * b.bmp.depth * Math.cos(bPartYaw);
            if (Math.abs(aViewY - bViewY) > 1e-4) return aViewY - bViewY;
            const aMidZ = a.partZ + (0.5 - a.pivotZ) * a.bmp.height;
            const bMidZ = b.partZ + (0.5 - b.pivotZ) * b.bmp.height;
            if (Math.abs(aMidZ - bMidZ) > 1e-4) return aMidZ - bMidZ;
            return a.part.zBias - b.part.zBias;
          });
          for (const { part, bmp, viewX, viewY, partZ, pivotX, pivotZ } of sortedFlat) {
            if (!bmp.flat) continue;
            const flatW = bmp.width * voxelUnit * (15.6 / 16);
            const flatH = bmp.height * voxelUnit * (15.6 / 16);
            const px = bufCx + viewX * voxelUnit;
            const midWorldZ = partZ + (0.5 - pivotZ) * bmp.height * part.worldTransform.stretchZ;
            const py =
              baseZ0Y -
              midWorldZ * voxelUnit * 0.78 +
              viewY * voxelUnit * 0.15;
            const relTilt = part.worldTransform.tilt - frame.pose.tilt;
            const rollOffset = part.worldTransform.roll ?? 0;
            const totalFlatRot = relTilt + rollOffset;
            sctx.save();
            if (part.worldTransform.opacity < 1) sctx.globalAlpha *= part.worldTransform.opacity;
            sctx.translate(px, py);
            if (Math.abs(totalFlatRot) > 1e-4) {
              sctx.rotate(totalFlatRot);
            }
            sctx.scale(part.worldTransform.scaleX, part.worldTransform.scaleY);
            sctx.drawImage(bmp.flat, -flatW * pivotX, -flatH * 0.5, flatW, flatH);
            topSurfaceY = Math.min(topSurfaceY, py - flatH * 0.5 - extraPad);
            sctx.restore();
          }
        } else {
          const step = lod === 'standard' && rigSpanZ >= 16 ? 2 : 1;
          const autoSub =
            rootExplode > 0.04
              ? 1
              : Math.max(
                  2,
                  Math.min(5, Math.ceil(voxelUnit * Math.max(1, camera.sliceSpacing) * 1.15))
                );
          const subSteps =
            renderStyle.subSliceSteps !== undefined
              ? Math.max(1, Math.min(6, renderStyle.subSliceSteps))
              : autoSub;

          interface SliceDrawItem {
            entry: (typeof partsWithBmp)[number];
            localZ: number;
            sliceBmp: HTMLCanvasElement;
            spriteW: number;
            spriteD: number;
            pivotLocalZ: number;
            pivotScreenX: number;
            pivotScreenY: number;
            partStretchZ: number;
            partPitch: number;
            partRoll: number;
            partYaw: number;
            cosPY: number;
            sinPY: number;
            sliceYaw: number;
            sliceCosY: number;
            sliceSinY: number;
            relTilt: number;
            hasRelTilt: boolean;
            screenTilt: number;
            hasScreenTilt: boolean;
            cosTilt: number;
            sinTilt: number;
            relSx: number;
            relSy: number;
            explodeMul: number;
            sortLayer: number;
            sortViewY: number;
            sortWorldZ: number;
          }

          const sliceDraws: SliceDrawItem[] = [];

          for (const entry of partsWithBmp) {
            const { part, bmp, viewX, viewY, partZ, pivotX, pivotY, pivotZ } = entry;
            const spriteW = bmp.width * voxelUnit * (15.8 / 16);
            const spriteD = bmp.depth * voxelUnit * (15.8 / 16);
            const partExplode = Math.max(explodeProp, part.explode);
            const explodeMul = 1 + partExplode * 0.85;
            const relSx = part.worldTransform.scaleX;
            const relSy = part.worldTransform.scaleY;
            const partStretchZ = part.worldTransform.stretchZ;
            const partPitch = part.worldTransform.pitch ?? 0;
            const partRoll = part.worldTransform.roll ?? 0;
            const partYaw = part.worldTransform.yaw + camera.yaw;
            const cosPY = Math.cos(partYaw);
            const sinPY = Math.sin(partYaw);
            const sinR = Math.sin(partRoll);
            const cosR = Math.cos(partRoll);
            const sinP = Math.sin(partPitch);
            const cosP = Math.cos(partPitch);
            const relTilt = part.worldTransform.tilt - frame.pose.tilt;
            const hasRelTilt = Math.abs(relTilt) > 1e-4;
            // Compute screen-space rigid tilt of the part's +Z axis from 3D pitch/roll + relTilt
            const uDx = sinR;
            const uDy = cosR * sinP;
            const uDz = cosR * cosP;
            const uViewX = uDx * cosPY - uDy * sinPY;
            const uViewY = uDx * sinPY + uDy * cosPY;
            const uScreenX = uViewX * voxelUnit;
            const uScreenUp =
              uDz * baseSlicePitch * camera.sliceSpacing - uViewY * voxelUnit * camera.pitchScale;
            const sinRelT = hasRelTilt ? Math.sin(relTilt) : 0;
            const cosRelT = hasRelTilt ? Math.cos(relTilt) : 1;
            const rotScreenX = uScreenX * cosRelT + uScreenUp * sinRelT;
            const rotScreenUp = -uScreenX * sinRelT + uScreenUp * cosRelT;
            const screenTilt = Math.atan2(rotScreenX, rotScreenUp);
            const hasScreenTilt = Math.abs(screenTilt) > 1e-4;
            const pivotLocalZ = pivotZ * bmp.height;
            const pivotScreenX = bufCx + viewX * voxelUnit;
            const pivotScreenY =
              baseZ0Y -
              partZ * explodeMul * baseSlicePitch * camera.sliceSpacing +
              viewY * voxelUnit * camera.pitchScale;
            const cxOff = (0.5 - pivotX) * bmp.width;
            const cyOff = (0.5 - pivotY) * bmp.depth;

            if (part.limbJoints) {
              const lj = part.limbJoints;
              const segments: Array<[[number, number, number], [number, number, number]]> = lj.mid
                ? [
                    [lj.root, lj.mid],
                    [lj.mid, lj.end],
                  ]
                : [[lj.root, lj.end]];
              const totalSegs = segments.length;
              const cosC = Math.cos(camera.yaw);
              const sinC = Math.sin(camera.yaw);

              segments.forEach(([a, b], segIdx) => {
                const segLen = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
                const samples = lj.samplesPerSegment ?? Math.max(3, Math.ceil(segLen));
                for (let i = 0; i < samples; i++) {
                  const u = (i + 0.5) / samples;
                  const globalU = (segIdx + u) / totalSegs;
                  const sliceIdx =
                    bmp.height <= 1
                      ? 0
                      : Math.max(
                          0,
                          Math.min(bmp.height - 1, Math.round((1 - globalU) * (bmp.height - 1)))
                        );
                  const sliceBmp = bmp.slices[sliceIdx];
                  if (!sliceBmp) continue;

                  const wx = a[0] + (b[0] - a[0]) * u;
                  const wy = a[1] + (b[1] - a[1]) * u;
                  const wz = a[2] + (b[2] - a[2]) * u;
                  const sRelX = wx - frame.pose.dx;
                  const sRelY = wy;
                  const sViewX = sRelX * cosC - sRelY * sinC;
                  const sViewY = sRelX * sinC + sRelY * cosC;
                  const sampleWorldZ = wz + frame.pose.dy;
                  const sampleScreenX = bufCx + sViewX * voxelUnit;
                  const sampleScreenY =
                    baseZ0Y -
                    sampleWorldZ * explodeMul * baseSlicePitch * camera.sliceSpacing +
                    sViewY * voxelUnit * camera.pitchScale;
                  const sSortWorldZ = sampleWorldZ * explodeMul;

                  sliceDraws.push({
                    entry,
                    localZ: sliceIdx,
                    sliceBmp,
                    spriteW,
                    spriteD,
                    pivotLocalZ: sliceIdx,
                    pivotScreenX: sampleScreenX,
                    pivotScreenY: sampleScreenY,
                    partStretchZ: 1,
                    partPitch: 0,
                    partRoll: 0,
                    partYaw,
                    cosPY,
                    sinPY,
                    sliceYaw: partYaw,
                    sliceCosY: cosPY,
                    sliceSinY: sinPY,
                    relTilt: 0,
                    hasRelTilt: false,
                    screenTilt: 0,
                    hasScreenTilt: false,
                    cosTilt: 1,
                    sinTilt: 0,
                    relSx,
                    relSy,
                    explodeMul,
                    sortLayer: Math.floor(sSortWorldZ / step),
                    sortViewY: sViewY,
                    sortWorldZ: sSortWorldZ,
                  });
                }
              });
              continue;
            }

            const partTwistYaw = part.worldTransform.twistYaw ?? 0;

            for (let localZ = 0; localZ < bmp.height; localZ += step) {
              const sliceBmp = bmp.slices[localZ];
              if (!sliceBmp) continue;
              const twistFrac =
                partTwistYaw !== 0 && bmp.height > 1
                  ? (localZ - pivotLocalZ) / (bmp.height - 1)
                  : 0;
              const sliceYaw = partYaw + twistFrac * partTwistYaw;
              const sliceCosY = sliceYaw === partYaw ? cosPY : Math.cos(sliceYaw);
              const sliceSinY = sliceYaw === partYaw ? sinPY : Math.sin(sliceYaw);
              const dzMid = (localZ + 0.5 * step - pivotLocalZ) * partStretchZ;
              const dxL = dzMid * sinR;
              const dz1 = dzMid * cosR;
              const dyL = dz1 * sinP;
              const dz2 = dz1 * cosP;
              const sortWorldZ = (partZ + dz2) * explodeMul;
              const sortViewY =
                viewY + (cxOff + dxL) * sliceSinY + (cyOff + dyL) * sliceCosY;
              const sortLayer = Math.floor(sortWorldZ / step);

              sliceDraws.push({
                entry,
                localZ,
                sliceBmp,
                spriteW,
                spriteD,
                pivotLocalZ,
                pivotScreenX,
                pivotScreenY,
                partStretchZ,
                partPitch,
                partRoll,
                partYaw,
                cosPY,
                sinPY,
                sliceYaw,
                sliceCosY,
                sliceSinY,
                relTilt,
                hasRelTilt,
                screenTilt,
                hasScreenTilt,
                cosTilt: cosRelT,
                sinTilt: sinRelT,
                relSx,
                relSy,
                explodeMul,
                sortLayer,
                sortViewY,
                sortWorldZ,
              });
            }
          }

          sliceDraws.sort((a, b) => {
            if (a.sortLayer !== b.sortLayer) return a.sortLayer - b.sortLayer;
            if (Math.abs(a.sortViewY - b.sortViewY) > 1e-3) return a.sortViewY - b.sortViewY;
            if (a.entry.part.zBias !== b.entry.part.zBias) {
              return a.entry.part.zBias - b.entry.part.zBias;
            }
            return a.sortWorldZ - b.sortWorldZ;
          });

          for (const item of sliceDraws) {
            const {
              entry,
              localZ,
              sliceBmp,
              spriteW,
              spriteD,
              pivotLocalZ,
              pivotScreenX,
              pivotScreenY,
              partStretchZ,
              partPitch,
              partRoll,
              sliceYaw,
              sliceCosY,
              sliceSinY,
              relTilt,
              hasRelTilt,
              screenTilt,
              hasScreenTilt,
              cosTilt,
              sinTilt,
              relSx,
              relSy,
              explodeMul,
            } = item;
            const { part, pivotX, pivotY } = entry;
            const sinR = Math.sin(partRoll);
            const cosR = Math.cos(partRoll);
            const sinP = Math.sin(partPitch);
            const cosP = Math.cos(partPitch);

            for (let sub = 0; sub < subSteps; sub++) {
              const dz = (localZ + (sub / subSteps) * step - pivotLocalZ) * partStretchZ;
              const dxL = dz * sinR;
              const dz1 = dz * cosR;
              const dyL = dz1 * sinP;
              const dz2 = dz1 * cosP;
              const shiftViewX = dxL * sliceCosY - dyL * sliceSinY;
              const shiftViewY = dxL * sliceSinY + dyL * sliceCosY;
              const hPx = dz2 * explodeMul * baseSlicePitch * camera.sliceSpacing;
              const sliceX =
                pivotScreenX + shiftViewX * voxelUnit + (hasRelTilt ? hPx * sinTilt : 0);
              const sliceY =
                pivotScreenY -
                (hasRelTilt ? hPx * cosTilt : hPx) +
                shiftViewY * voxelUnit * camera.pitchScale;

              sctx.save();
              if (part.worldTransform.opacity < 1) sctx.globalAlpha *= part.worldTransform.opacity;
              sctx.translate(sliceX, sliceY);
              if (hasScreenTilt) {
                sctx.rotate(screenTilt);
              }
              sctx.scale(relSx, relSy * camera.pitchScale);
              sctx.rotate(sliceYaw);
              sctx.drawImage(sliceBmp, -spriteW * pivotX, -spriteD * pivotY, spriteW, spriteD);
              sctx.restore();
              topSurfaceY = Math.min(topSurfaceY, sliceY - spriteD * 0.32 - extraPad);
            }
          }
        }

        if (renderStyle.showSkeleton) {
          const cosC = Math.cos(camera.yaw);
          const sinC = Math.sin(camera.yaw);
          const projPt = (wx: number, wy: number, wz: number): [number, number] => {
            const rx = wx - frame.pose.dx;
            const ry = wy;
            const vx = rx * cosC - ry * sinC;
            const vy = rx * sinC + ry * cosC;
            const worldZ = wz + frame.pose.dy;
            const sx = baseCx + vx * voxelUnit;
            const sy =
              groundY -
              baseSlicePitch * 1.0 -
              worldZ * (1 + rootExplode * 0.85) * baseSlicePitch * camera.sliceSpacing +
              vy * voxelUnit * camera.pitchScale;
            return [sx, sy];
          };
          for (const { part } of partsWithBmp) {
            if (part.limbJoints) {
              const lj = part.limbJoints;
              const pts: Array<[number, number]> = [projPt(lj.root[0], lj.root[1], lj.root[2])];
              if (lj.mid) pts.push(projPt(lj.mid[0], lj.mid[1], lj.mid[2]));
              pts.push(projPt(lj.end[0], lj.end[1], lj.end[2]));
              skeletonShapes.push({ pts, isLimb: true });
            } else {
              skeletonShapes.push({
                pts: [projPt(part.worldTransform.x, part.worldTransform.y, part.worldTransform.z)],
                isLimb: false,
              });
            }
          }
        }
      }
    } else if (effectiveRig.rootModel) {
      const bitmaps = getModelBitmaps(
        effectiveRig.rootModel,
        frame.frameId,
        resolvedPalette,
        renderStyle.depthShading,
        cacheKey ?? effectiveRig.id
      );
      if (bitmaps) {
        const refDim = Math.max(bitmaps.width, bitmaps.depth, bitmaps.height);
        const topY = drawBitmapStack(
          sctx,
          bitmaps,
          bufCx,
          bufCy,
          effectiveSize,
          refDim,
          frame.pose.yaw + camera.yaw,
          frame.pose.stretchZ,
          rootExplode,
          1,
          isStack,
          lod,
          camera,
          renderStyle
        );
        topSurfaceY = topY - extraPad;
      }
    }

    if (renderStyle.outline === false) {
      ctx.drawImage(
        stackBuf,
        0,
        0,
        targetW,
        targetH,
        -extraPad,
        -extraPad,
        bufCanvasSize,
        bufCanvasSize
      );
    } else {
      const outlineColor =
        typeof renderStyle.outline === 'object' ? renderStyle.outline.color : sem.outline;
      const off =
        typeof renderStyle.outline === 'object'
          ? renderStyle.outline.width
          : effectiveSize >= 120
            ? 1
            : 1;

      const octx = outlineBuf.getContext('2d')!;
      octx.setTransform(1, 0, 0, 1, 0, 0);
      octx.globalCompositeOperation = 'source-over';
      octx.clearRect(0, 0, targetW, targetH);
      octx.drawImage(stackBuf, 0, 0, targetW, targetH, 0, 0, targetW, targetH);
      octx.globalCompositeOperation = 'source-in';
      octx.fillStyle = outlineColor;
      octx.fillRect(0, 0, targetW, targetH);

      ctx.drawImage(
        outlineBuf,
        0,
        0,
        targetW,
        targetH,
        -extraPad - off,
        -extraPad,
        bufCanvasSize,
        bufCanvasSize
      );
      ctx.drawImage(
        outlineBuf,
        0,
        0,
        targetW,
        targetH,
        -extraPad + off,
        -extraPad,
        bufCanvasSize,
        bufCanvasSize
      );
      ctx.drawImage(
        outlineBuf,
        0,
        0,
        targetW,
        targetH,
        -extraPad,
        -extraPad - off,
        bufCanvasSize,
        bufCanvasSize
      );
      ctx.drawImage(
        outlineBuf,
        0,
        0,
        targetW,
        targetH,
        -extraPad,
        -extraPad + off,
        bufCanvasSize,
        bufCanvasSize
      );
      ctx.drawImage(
        stackBuf,
        0,
        0,
        targetW,
        targetH,
        -extraPad,
        -extraPad,
        bufCanvasSize,
        bufCanvasSize
      );
    }

    if (renderStyle.showSkeleton && skeletonShapes.length > 0) {
      ctx.save();
      ctx.lineWidth = 1.6;
      for (const shape of skeletonShapes) {
        if (shape.isLimb && shape.pts.length >= 2) {
          ctx.strokeStyle = '#38bdf8';
          ctx.beginPath();
          ctx.moveTo(shape.pts[0][0], shape.pts[0][1]);
          for (let i = 1; i < shape.pts.length; i++) {
            ctx.lineTo(shape.pts[i][0], shape.pts[i][1]);
          }
          ctx.stroke();
        }
        ctx.fillStyle = shape.isLimb ? '#fbbf24' : '#38bdf8';
        for (const [jx, jy] of shape.pts) {
          ctx.beginPath();
          ctx.arc(jx, jy, shape.isLimb ? 2.4 : 2.0, 0, Math.PI * 2);
          ctx.fill();
        }
      }
      ctx.restore();
    }
  }

  const supportsExp = character?.supportsExpression ?? effectiveRig.supportsExpression ?? false;
  if (showLayer('L2') && supportsExp) {
    const exp = frame.expression;
    const isBlinking = allowMotion && frame.clipId === 'idle' && artTick % 26 === 25;
    const facingFront = renderMode === 'flat' || Math.cos(frame.pose.yaw + camera.yaw) > 0.45;
    if (facingFront && (exp !== 'neutral' || isBlinking)) {
      const fy = topSurfaceY + unit * 4.2;
      const fx = baseCx + Math.sin(frame.pose.yaw + camera.yaw) * unit * 2.2;
      if (isBlinking || exp === 'sleepy') {
        ctx.fillStyle = sem.ink;
        ctx.fillRect(
          Math.round(fx - unit * 2.4),
          Math.round(fy),
          Math.ceil(unit * 1.6),
          Math.ceil(unit * 0.7)
        );
        ctx.fillRect(
          Math.round(fx + unit * 0.8),
          Math.round(fy),
          Math.ceil(unit * 1.6),
          Math.ceil(unit * 0.7)
        );
      } else if (exp === 'happy') {
        ctx.fillStyle = sem.success;
        ctx.fillRect(
          Math.round(fx - unit * 2.5),
          Math.round(fy - unit * 0.5),
          Math.ceil(unit * 1.5),
          Math.ceil(unit)
        );
        ctx.fillRect(
          Math.round(fx + unit * 1.0),
          Math.round(fy - unit * 0.5),
          Math.ceil(unit * 1.5),
          Math.ceil(unit)
        );
      } else if (exp === 'alert') {
        ctx.fillStyle = sem.warning;
        ctx.fillRect(
          Math.round(fx - unit * 2.3),
          Math.round(fy - unit * 0.8),
          Math.ceil(unit * 1.3),
          Math.ceil(unit * 1.7)
        );
        ctx.fillRect(
          Math.round(fx + unit * 1.0),
          Math.round(fy - unit * 0.8),
          Math.ceil(unit * 1.3),
          Math.ceil(unit * 1.7)
        );
      } else if (exp === 'dizzy') {
        ctx.fillStyle = sem.error;
        ctx.fillRect(
          Math.round(fx - unit * 2.4),
          Math.round(fy - unit * 0.3),
          Math.ceil(unit * 1.5),
          Math.ceil(unit * 0.8)
        );
        ctx.fillRect(
          Math.round(fx + unit * 0.9),
          Math.round(fy + unit * 0.3),
          Math.ceil(unit * 1.5),
          Math.ceil(unit * 0.8)
        );
      } else if (exp === 'laser') {
        ctx.fillStyle = sem.error;
        ctx.fillRect(
          Math.round(fx - unit * 2.5),
          Math.round(fy - unit * 0.5),
          Math.ceil(unit * 1.8),
          Math.ceil(unit * 1.4)
        );
        ctx.fillRect(
          Math.round(fx + unit * 0.7),
          Math.round(fy - unit * 0.5),
          Math.ceil(unit * 1.8),
          Math.ceil(unit * 1.4)
        );
      } else {
        ctx.fillStyle = sem.info;
        ctx.fillRect(
          Math.round(fx - unit * 2.3),
          Math.round(fy),
          Math.ceil(unit * 1.6),
          Math.ceil(unit * 0.8)
        );
        ctx.fillRect(
          Math.round(fx + unit * 0.7),
          Math.round(fy),
          Math.ceil(unit * 1.6),
          Math.ceil(unit * 0.8)
        );
      }
    }
  }

  if (showLayer('L3') && frame.prop) {
    drawProp(
      ctx,
      frame.prop,
      baseCx + unit * 6.4,
      baseCy + unit * 1.2,
      unit * 0.95,
      allowMotion ? artTick : 0,
      sem
    );
  }

  ctx.restore();

  runPlugins(combinedPlugins, 'after-body', pluginCtx);

  drawForegroundFx(
    ctx,
    frame,
    metrics,
    offsetX,
    offsetY,
    sem,
    allowMotion,
    artTick,
    showLayer('L0'),
    showLayer('L4'),
    showLayer('L5'),
    effectEnv,
    effectRegistry
  );

  runPlugins(combinedPlugins, 'after-fx', pluginCtx);
}

export function renderVoxletToCanvas(canvas: HTMLCanvasElement, opts: RenderOptions): void {
  const { size } = opts;
  const metrics = resolveSpriteMetrics(size);
  const { bleed, canvasSize, baseCx, groundY } = metrics;
  const dpr = Math.min(typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1, 3);
  const targetW = Math.round(canvasSize * dpr);
  const targetH = Math.round(canvasSize * dpr);

  if (canvas.width !== targetW || canvas.height !== targetH || canvas.style.left !== `${-bleed}px`) {
    canvas.width = targetW;
    canvas.height = targetH;
    canvas.style.width = `${canvasSize}px`;
    canvas.style.height = `${canvasSize}px`;
    canvas.style.left = `${-bleed}px`;
    canvas.style.top = `${-bleed}px`;
  }

  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, canvasSize, canvasSize);
  ctx.imageSmoothingEnabled = false;

  drawVoxlet(ctx, {
    ...opts,
    originX: baseCx,
    originY: groundY,
  });
}
