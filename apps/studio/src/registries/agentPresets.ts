import type { VoxletAgentState, VoxletAgentStateMachineSpec } from '@voxlet/web';

export type AgentStateMachinePresetId = 'standard' | 'expressive' | 'calm';

export const STATE_MACHINE_PRESETS: readonly { value: AgentStateMachinePresetId; label: string; labelZh: string }[] = [
  { value: 'standard', label: 'Standard', labelZh: '标准' },
  { value: 'expressive', label: 'Expressive', labelZh: '灵动' },
  { value: 'calm', label: 'Calm', labelZh: '静谧' },
];

function pickClipMatching(clips: string[], keywords: string[], fallback: string): string {
  if (clips.length === 0) return fallback;
  for (const kw of keywords) {
    const found = clips.find((c) => c.toLowerCase().includes(kw));
    if (found) return found;
  }
  return fallback;
}

const PREFERRED_ACTION_ORDER = [
  'idle',
  'thinking',
  'working',
  'coding',
  'talking',
  'eat_rice',
  'celebrate',
  'pout',
  'sleep',
  'error',
] as const;

export function pickActionsSequence(clipIds: string[], maxCount = 6): string[] {
  const unique = Array.from(new Set(clipIds.filter(Boolean)));
  const ordered: string[] = [];
  for (const pref of PREFERRED_ACTION_ORDER) {
    if (unique.includes(pref) && !ordered.includes(pref)) {
      ordered.push(pref);
    }
  }
  for (const id of unique) {
    if (!ordered.includes(id)) ordered.push(id);
  }
  return ordered.slice(0, maxCount);
}

export function buildAgentStateMachineSpec(
  preset: AgentStateMachinePresetId,
  clips: string[],
  defaultState: VoxletAgentState,
  secondaryMotionEnabled: boolean
): VoxletAgentStateMachineSpec {
  const transitionScale = preset === 'expressive' ? 0.72 : preset === 'calm' ? 1.45 : 1.0;
  const boostScale = preset === 'expressive' ? 1.35 : preset === 'calm' ? 0.72 : 1.0;

  const firstClip = clips[0] ?? 'idle';
  const idleClip = pickClipMatching(clips, ['idle', 'stand', 'rest'], firstClip);
  const thinkingClip = pickClipMatching(clips, ['think', 'ponder', 'idle'], idleClip);
  const codingClip = pickClipMatching(clips, ['cod', 'work', 'type', 'walk'], idleClip);
  const talkingClip = pickClipMatching(
    clips,
    ['talk', 'speak', 'eat', 'happy', 'celebrat', 'idle'],
    idleClip
  );
  const celebrateClip = pickClipMatching(
    clips,
    ['celebrat', 'happy', 'cheer', 'eat', 'jump'],
    idleClip
  );
  const errorClip = pickClipMatching(clips, ['err', 'pout', 'angry', 'shock', 'sad'], idleClip);
  const sleepingClip = pickClipMatching(clips, ['sleep', 'nap', 'rest', 'idle'], idleClip);

  const rule = (state: VoxletAgentState, clip_id: string, baseMs: number, baseBoost: number) => ({
    state,
    clip_id,
    transition_ms: Math.round(baseMs * transitionScale),
    motion_boost: Number((baseBoost * boostScale).toFixed(2)),
  });

  const baseSecondary =
    preset === 'expressive'
      ? {
          breathing_amp: 0.55,
          breathing_hz: 0.65,
          sway_amp_rad: 0.055,
          sway_hz: 0.48,
          squash_strength: 0.05,
          blink_interval_ms: 2200,
        }
      : preset === 'calm'
        ? {
            breathing_amp: 0.24,
            breathing_hz: 0.34,
            sway_amp_rad: 0.02,
            sway_hz: 0.22,
            squash_strength: 0.015,
            blink_interval_ms: 4200,
          }
        : {
            breathing_amp: 0.35,
            breathing_hz: 0.45,
            sway_amp_rad: 0.035,
            sway_hz: 0.32,
            squash_strength: 0.03,
            blink_interval_ms: 3000,
          };

  return {
    default_state: defaultState,
    rules: [
      rule('idle', idleClip, 280, 1.0),
      rule('thinking', thinkingClip, 260, 0.85),
      rule('coding', codingClip, 220, 1.25),
      rule('talking', talkingClip, 200, 1.2),
      rule('celebrate', celebrateClip, 180, 1.45),
      rule('error', errorClip, 180, 1.15),
      rule('sleeping', sleepingClip, 420, 0.55),
    ],
    secondary_motion: secondaryMotionEnabled
      ? baseSecondary
      : {
          ...baseSecondary,
          breathing_amp: 0,
          sway_amp_rad: 0,
          squash_strength: 0,
        },
  };
}
