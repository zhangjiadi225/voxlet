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
  | { cmd: 'playActorClip'; actor_id: string; clip_id: string };

export type VoxletEngineEvent =
  | { event: 'ready'; bundle_id: string; chunks: number; bricks: number; actors: number }
  | { event: 'directorCueChanged'; cue_id: string; active: boolean }
  | { event: 'presetReached'; id: string };

export interface WasmVoxletEngineInstance {
  loadVxc(bytes: Uint8Array): void;
  sendPacket(jsonPacket: string): void;
  resize(width: number, height: number): void;
  stepAndRender(dtMs: number): string | undefined | null;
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
