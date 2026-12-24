/**
 * Single Source of Truth for Host <-> Rust Engine (`voxlet_sim::packet`) lightweight messages.
 * Shared across `@voxlet/web`, `@voxlet/react-native`, and `@voxlet/studio`.
 */
export type VoxletHostPacket =
  | { cmd: 'setNightBlend'; value: number }
  | { cmd: 'panCamera'; dx: number; dy: number }
  | { cmd: 'zoomCamera'; factor: number }
  | { cmd: 'orbitCamera'; dyaw: number; dpitch: number }
  | { cmd: 'selectPreset'; id: string }
  | { cmd: 'setTourPlaying'; playing: boolean }
  | { cmd: 'setPaused'; paused: boolean }
  | { cmd: 'setTimeScale'; scale: number }
  | { cmd: 'seekTimeMs'; time_ms: number }
  | { cmd: 'playActorClip'; actor_id: string; clip_id: string }
  | {
      cmd: 'seekActorClip';
      actor_id: string;
      clip_id: string;
      progress: number;
      frame_index?: number | null;
    }
  | { cmd: 'setShatter'; amount: number }
  | { cmd: 'triggerShatter' }
  | { cmd: 'setImplode'; amount: number }
  | { cmd: 'triggerImplode' }
  | {
      cmd: 'setTransitionConfig';
      p1x: number;
      p1y: number;
      p2x: number;
      p2y: number;
      duration_ms: number;
      subframe_smooth: boolean;
      clip_morph: boolean;
      arc_strength: number;
    };

export type VoxletEngineEvent =
  | { event: 'ready'; bundle_id: string; chunks: number; bricks: number; actors: number }
  | { event: 'directorCueChanged'; cue_id: string; active: boolean }
  | { event: 'presetReached'; id: string };

export interface VoxletInspectionClip {
  id: string;
  durationMs: number;
  frameCount: number;
  startFrame: number;
  keyframeIndices: number[];
}

export interface VoxletInspectionMeta {
  bundleId: string;
  title: string;
  cardWidth: number;
  cardHeight: number;
  totalFrames: number;
  actorId: string;
  clips: VoxletInspectionClip[];
  frameDeltas: number[];
}

export interface VoxletParticleColor {
  hex: string;
  r: number;
  g: number;
  b: number;
  count: number;
  pct: number;
}

export interface VoxletParticleSample {
  idx: number;
  x: number;
  y: number;
  r: number;
  g: number;
  b: number;
  a: number;
  hex: string;
}

export interface VoxletFrameParticles {
  width: number;
  height: number;
  totalCells: number;
  activeCount: number;
  coveragePct: number;
  bbox: [number, number, number, number];
  centroid: [number, number];
  deltaFromPrev: number;
  dominantColors: VoxletParticleColor[];
  sampleParticles: VoxletParticleSample[];
}

export interface VoxletPlaybackTelemetry {
  actorId: string;
  clipId: string;
  durationMs: number;
  progress: number;
  clipClockMs: number;
  localFrameIdx: number;
  frameCount: number;
  globalFrameIdx: number;
  prevFrameIdx: number;
  frameBlend: number;
  morphActive: boolean;
  paused: boolean;
  timeScale: number;
  shatterAmount: number;
  shatterMode: number;
  particles: VoxletFrameParticles | null;
}

export interface WasmVoxletEngineInstance {
  loadVxc(bytes: Uint8Array): void;
  sendPacket(jsonPacket: string): void;
  resize(width: number, height: number): void;
  stepAndRender(dtMs: number): string | undefined | null;
  getInspectionMetaJson?(): string;
  getPlaybackTelemetryJson?(): string;
  getFrameRgba?(frameIndex: number): Uint8Array;
  getFrameParticlesJson?(frameIndex: number): string;
  free?(): void;
}

export interface WasmVoxletModule {
  default?: (wasmUrl?: string | URL) => Promise<unknown>;
  WasmVoxletEngine: {
    createOnCanvas(
      canvas: HTMLCanvasElement,
      pixelUpscale: number
    ): Promise<WasmVoxletEngineInstance>;
  };
}

export function encodeVoxletPacket(packet: VoxletHostPacket): string {
  return JSON.stringify(packet);
}

export function decodeVoxletEvents(rawJson: string): VoxletEngineEvent[] {
  try {
    const parsed = JSON.parse(rawJson);
    return Array.isArray(parsed) ? (parsed as VoxletEngineEvent[]) : [];
  } catch {
    return [];
  }
}
