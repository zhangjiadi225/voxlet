/**
 * Shared Host <-> Rust Engine lightweight packet protocol (identical across React Native & Web WASM).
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
  | { cmd: 'seekTimeMs'; time_ms: number };

export type VoxletEngineEvent =
  | { event: 'ready'; bundle_id: string; chunks: number; bricks: number; actors: number }
  | { event: 'directorCueChanged'; cue_id: string; active: boolean }
  | { event: 'presetReached'; id: string };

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
