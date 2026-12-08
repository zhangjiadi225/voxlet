import type {
  AnyEffectSpec,
  EvaluatedFrame,
  SpriteMetrics,
  ViewCamera,
} from '@voxlet/core';
import type { SemanticPalette } from './renderer.js';

export interface EffectRenderEnv {
  metrics: SpriteMetrics;
  sem: SemanticPalette;
  allowMotion: boolean;
  artTick: number;
  originX: number;
  originY: number;
  camera: Required<ViewCamera>;
  frame: EvaluatedFrame;
}

export interface EffectRenderer {
  type: string;
  layer: 'back' | 'front';
  draw: (
    ctx: CanvasRenderingContext2D,
    spec: AnyEffectSpec,
    env: EffectRenderEnv
  ) => void;
}

export type RenderPhase = 'before-body' | 'after-body' | 'after-fx';

export interface CustomRenderHookContext {
  ctx: CanvasRenderingContext2D;
  originX: number;
  originY: number;
  size: number;
  frame: EvaluatedFrame;
  camera: Required<ViewCamera>;
  metrics: SpriteMetrics;
  sem: SemanticPalette;
}

export interface RenderPlugin {
  id: string;
  phase: RenderPhase;
  render: (context: CustomRenderHookContext) => void;
}

export class WebRenderRegistry {
  private effects = new Map<string, EffectRenderer>();
  private plugins = new Map<string, RenderPlugin>();

  public registerEffect(renderer: EffectRenderer): void {
    this.effects.set(`${renderer.layer}:${renderer.type}`, renderer);
  }

  public unregisterEffect(type: string, layer?: 'back' | 'front'): void {
    if (layer) {
      this.effects.delete(`${layer}:${type}`);
    } else {
      this.effects.delete(`back:${type}`);
      this.effects.delete(`front:${type}`);
    }
  }

  public getEffect(type: string, layer: 'back' | 'front'): EffectRenderer | undefined {
    return this.effects.get(`${layer}:${type}`);
  }

  public registerPlugin(plugin: RenderPlugin): void {
    this.plugins.set(plugin.id, plugin);
  }

  public unregisterPlugin(id: string): void {
    this.plugins.delete(id);
  }

  public listPlugins(phase?: RenderPhase): RenderPlugin[] {
    const all = Array.from(this.plugins.values());
    return phase ? all.filter((p) => p.phase === phase) : all;
  }
}

export const defaultWebRegistry = new WebRenderRegistry();
