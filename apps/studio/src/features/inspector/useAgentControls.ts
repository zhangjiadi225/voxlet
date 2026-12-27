import { useEffect, useRef, useState, type RefObject } from 'react';
import type { VoxletAgentState, VoxletSpeechBubble, VoxletStageHandle } from '@voxlet/web';
import { buildAgentStateMachineSpec, type AgentStateMachinePresetId, type StudioClip } from '../../registries';
import { eventPacket } from '../../playback';

export function useAgentControls(stage: RefObject<VoxletStageHandle | null>, status: (text: string) => void) {
  const [state, setState] = useState<VoxletAgentState>('idle');
  const [audio, setAudio] = useState(0);
  const [emotion, setEmotion] = useState<string | null>(null);
  const [secondary, setSecondary] = useState(false);
  const [preset, setPreset] = useState<AgentStateMachinePresetId>('standard');
  const [active, setActive] = useState(false);
  const [localBubble, setLocalBubble] = useState<{ bubble: VoxletSpeechBubble; expiresAt: number } | null>(null);
  const [engineBubble, setEngineBubble] = useState<VoxletSpeechBubble | null>(null);
  // An already scheduled demo can start after the user changes this switch.
  const secondaryRef = useRef(secondary);
  secondaryRef.current = secondary;

  function syncMotion() {
    stage.current?.sendPacket({
      cmd: 'setSecondaryMotion', enabled: secondary,
      breathing_amp: secondary ? 0.35 : 0, sway_amp: secondary ? 0.035 : 0,
    });
    if (!secondary) stage.current?.sendPacket({ cmd: 'setLookAt', actor_id: '*', x: 0, y: 0 });
  }
  useEffect(syncMotion, [stage, secondary]);

  useEffect(() => {
    if (!localBubble) return;
    const remain = Math.max(0, localBubble.expiresAt - Date.now());
    const timer = window.setTimeout(() => setLocalBubble(null), remain);
    return () => window.clearTimeout(timer);
  }, [localBubble]);

  function install(next: AgentStateMachinePresetId, clips: string[], initial: VoxletAgentState) {
    const spec = buildAgentStateMachineSpec(next, clips, initial, secondaryRef.current);
    stage.current?.sendPacket({ cmd: 'setAgentStateMachine', spec });
    return spec.rules.length;
  }

  function currentClipIds(fallback: StudioClip[]) {
    const clips = stage.current?.getInspectionMeta()?.clips ?? fallback;
    return clips.map(clip => clip.id);
  }

  function onReady(fallback: StudioClip[]) {
    syncMotion();
    if (active) install(preset, currentClipIds(fallback), state);
  }

  function beginDemo(fallback: StudioClip[]) {
    setPreset('expressive');
    setActive(true);
    install('expressive', currentClipIds(fallback), 'thinking');
  }

  function selectPreset(next: AgentStateMachinePresetId, clips: string[]) {
    setPreset(next);
    if (!active) return;
    const count = install(next, clips, state);
    status(`state machine updated (${next} · ${count} rules)`);
  }

  function applyPreset(next: AgentStateMachinePresetId, enabled: boolean, clips: string[]) {
    setPreset(next);
    setActive(enabled);
    if (enabled) {
      const count = install(next, clips, state);
      status(`state machine applied (${next} · ${count} rules)`);
      return;
    }
    stage.current?.sendPacket({
      cmd: 'setAgentStateMachine',
      spec: {
        default_state: 'idle', rules: [],
        secondary_motion: {
          breathing_amp: secondary ? 0.35 : 0, breathing_hz: 0.45,
          sway_amp_rad: secondary ? 0.035 : 0, sway_hz: 0.32,
          squash_strength: secondary ? 0.025 : 0, blink_interval_ms: 3600,
        },
      },
    });
    status('state machine custom rules disabled');
  }

  function changeState(actor: string, next: VoxletAgentState) {
    setState(next);
    stage.current?.sendPacket(eventPacket({ kind: 'agent_state', actor_id: actor, state: next }, actor));
  }

  function triggerEmotion(actor: string, next: string) {
    setEmotion(next);
    stage.current?.sendPacket(eventPacket({ kind: 'set_emotion', actor_id: actor, emotion: next, intensity: 1 }, actor));
  }

  function changeAudio(actor_id: string, level: number) {
    setAudio(level);
    stage.current?.sendPacket({ cmd: 'setAudioLevel', actor_id, level });
  }

  function say(actor: string, text: string, emoji: string, duration: number) {
    stage.current?.sendPacket(eventPacket({
      kind: 'speech_bubble', actor_id: actor, text, emoji, duration_ms: duration,
    }, actor));
    setLocalBubble({
      bubble: { actor_id: actor, text, emoji, remaining_ms: duration, world_pos: [0, 0, 0] },
      expiresAt: Date.now() + duration,
    });
  }

  return {
    state, audio, emotion, preset, active, secondary, setSecondary, setActive,
    bubble: engineBubble ?? localBubble?.bubble ?? null, setEngineBubble,
    onReady, beginDemo, selectPreset, applyPreset, changeState, changeAudio, triggerEmotion, say,
  };
}
