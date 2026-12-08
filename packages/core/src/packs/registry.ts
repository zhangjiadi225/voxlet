import type {
  ActorRigSpec,
  CharacterSpec,
  DualThemePalette,
  EasingFunction,
  MotionClip,
  StylePack,
} from '../types.js';
import { getRegisteredEasing, registerEasing as registerGlobalEasing } from '../motion/math.js';

export class VoxletRegistry {
  private packs = new Map<string, StylePack>();
  private palettes = new Map<string, DualThemePalette>();
  private clips = new Map<string, MotionClip>();
  private rigs = new Map<string, ActorRigSpec>();

  public registerStylePack(pack: StylePack): void {
    this.packs.set(pack.id, pack);
  }

  public registerPalette(palette: DualThemePalette): void {
    this.palettes.set(palette.id, palette);
  }

  public registerClip(clip: MotionClip): void {
    this.clips.set(clip.id, clip);
  }

  public getClip(clipId: string): MotionClip | undefined {
    return this.clips.get(clipId);
  }

  public listClips(): MotionClip[] {
    return Array.from(this.clips.values());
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
    return this.packs.get(packId);
  }

  public listPacks(): StylePack[] {
    return Array.from(this.packs.values());
  }

  public getCharacter(packId: string, charId: string): CharacterSpec | undefined {
    return this.packs.get(packId)?.characters[charId];
  }

  public getPalette(paletteId: string): DualThemePalette | undefined {
    return this.palettes.get(paletteId);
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
