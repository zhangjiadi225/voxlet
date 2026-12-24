export type VoxletHostPacket =
  | { cmd: 'setNightBlend'; value: number }
  | { cmd: 'panCamera'; dx: number; dy: number }
  | { cmd: 'zoomCamera'; factor: number }
  | { cmd: 'orbitCamera'; dyaw: number; dpitch: number }
  | { cmd: 'selectPreset'; id: string }
  | { cmd: 'setTourPlaying'; playing: boolean }
  | { cmd: 'setPaused'; paused: boolean }
  | { cmd: 'setTimeScale'; scale: number }
  | { cmd: 'seekTimeMs'; time_ms: number };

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
    createOnCanvas(canvas: HTMLCanvasElement, pixelUpscale: number): Promise<WasmVoxletEngineInstance>;
  };
}
