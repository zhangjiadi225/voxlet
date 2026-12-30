// Shared by the Studio library and the card compiler. A loop boundary is a
// playback key pointing to frame zero, never an extra drawing in this count.
export const BESTIARY_MOTION = [
  { id: 'idle',      label: 'idle · Idle',           frames: 32, durationMs: 2000 },
  { id: 'thinking',  label: 'thinking · Thinking',   frames: 28, durationMs: 1750 },
  { id: 'working',   label: 'working · Working',     frames: 24, durationMs: 1200 },
  { id: 'talking',   label: 'talking · Talking',     frames: 24, durationMs: 1200 },
  { id: 'celebrate', label: 'celebrate · Celebrate', frames: 24, durationMs: 1200 },
  { id: 'error',     label: 'error · Alert',         frames: 20, durationMs: 1000 },
  { id: 'sleep',     label: 'sleep · Sleep',         frames: 28, durationMs: 2800 },
] as const;

export const BESTIARY_FRAME_COUNT = BESTIARY_MOTION.reduce((sum, clip) => sum + clip.frames, 0);

export function bestiaryClips(day: string, night: string) {
  return BESTIARY_MOTION.map(({ id, label, frames }) => ({
    id, label, frames, previewGif: id === 'sleep' ? night : day,
  }));
}
