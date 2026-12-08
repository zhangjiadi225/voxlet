import type {
  ActorRigSpec,
  CharacterSpec,
  DualThemePalette,
  EasingFunction,
  MotionClip,
  StylePack,
} from '../types.js';
import { BUILTIN_PACKS } from './builtinPacks.js';
import { BUILTIN_PALETTES } from './palettes.js';
import { UNIVERSAL_CLIPS } from '../motion/universalClips.js';
import { getRegisteredEasing, registerEasing as registerGlobalEasing } from '../motion/math.js';

export class VoxletRegistry {
  private packs = new Map<string, StylePack>();
  private palettes = new Map<string, DualThemePalette>();
  private clips = new Map<string, MotionClip>();
  private rigs = new Map<string, ActorRigSpec>();

  constructor() {
    Object.values(BUILTIN_PACKS).forEach((p) => this.packs.set(p.id, p));
    Object.values(BUILTIN_PALETTES).forEach((pal) => this.palettes.set(pal.id, pal));
    Object.values(UNIVERSAL_CLIPS).forEach((c) => this.clips.set(c.id, c));
  }

  public registerStylePack(pack: StylePack): void {
    this.packs.set(pack.id, pack);
  }

  public registerPalette(palette: DualThemePalette): void {
    this.palettes.set(palette.id, palette);
  }

  public registerClip(clip: MotionClip): void {
    this.clips.set(clip.id, clip);
  }

  public registerRig(rig: ActorRigSpec): void {
    this.rigs.set(rig.id, rig);
  }

  public getRig(rigId: string): ActorRigSpec | undefined {
    return this.rigs.get(rigId);
  }

  public listRigs(): ActorRigSpec[] {
    return Array.from(this.rigs.values());
  }

  public registerEasing(name: string, fn: EasingFunction): void {
    registerGlobalEasing(name, fn);
  }

  public getEasing(name: string): EasingFunction | undefined {
    return getRegisteredEasing(name);
  }

  public getPack(packId: string): StylePack | undefined {
    return this.packs.get(packId) ?? this.packs.get('pixel-buddy');
  }

  public listPacks(): StylePack[] {
    return Array.from(this.packs.values());
  }

  public getCharacter(packId: string, charId: string): CharacterSpec {
    const pack = this.packs.get(packId);
    const ch = pack?.characters[charId];
    if (ch) return ch;
    return BUILTIN_PACKS['pixel-buddy'].characters.catbot;
  }

  public getPalette(paletteId: string): DualThemePalette {
    return this.palettes.get(paletteId) ?? BUILTIN_PALETTES.ink;
  }

  public listPalettes(): DualThemePalette[] {
    return Array.from(this.palettes.values());
  }

  public getGlobalClipsMap(): Record<string, MotionClip> {
    const out: Record<string, MotionClip> = {};
    this.clips.forEach((v, k) => {
      out[k] = v;
    });
    return out;
  }
}

export const defaultRegistry = new VoxletRegistry();
