import React, { useState } from 'react';
import type { VoxletAgentState } from '@voxlet/web';
import {
  INSPECTOR_TABS,
  type InspectorTabId,
  type StudioAsset,
} from '../../registries';
import { BORDER, MONO, panelSectionStyle, sectionTitleStyle } from '../../shared';
import { CurveEditor, type CubicBezierCurve } from './CurveEditor';

export type AgentStateMachinePresetId = 'standard' | 'expressive' | 'calm';

const AGENT_STATE_OPTIONS: readonly { id: VoxletAgentState; label: string }[] = [
  { id: 'idle', label: 'Idle' },
  { id: 'thinking', label: 'Think' },
  { id: 'coding', label: 'Code' },
  { id: 'talking', label: 'Talk' },
  { id: 'celebrate', label: 'Celebrate' },
  { id: 'error', label: 'Error' },
  { id: 'sleeping', label: 'Sleep' },
];

const EMOTION_BURST_OPTIONS: readonly { id: string; label: string }[] = [
  { id: 'sparkle', label: '✨ Sparkle' },
  { id: 'love', label: '❤️ Love' },
  { id: 'idea', label: '💡 Idea' },
  { id: 'error', label: '⚡ Error' },
  { id: 'sleepy', label: '💤 Sleepy' },
];

const STATE_MACHINE_PRESETS: readonly { id: AgentStateMachinePresetId; label: string }[] = [
  { id: 'standard', label: 'Standard' },
  { id: 'expressive', label: 'Expressive' },
  { id: 'calm', label: 'Calm' },
];

export interface InspectorPanelProps {
  activeTab: InspectorTabId;
  onChangeTab: (tab: InspectorTabId) => void;
  selectedAsset: StudioAsset;
  nightBlend: number;
  dragMode: 'pan' | 'orbit';
  tourPlaying: boolean;
  activePresetId: string;
  pixelUpscale: number;
  pixelUpscaleOverridden: boolean;
  subframeSmooth: boolean;
  clipMorph: boolean;
  morphOnSwitch: boolean;
  morphStyle: number;
  durationMs: number;
  arcStrength: number;
  effectMode: 'shatter' | 'implode';
  deformAmount: number;
  curve: CubicBezierCurve;
  playheadT: number;
  activeClipId: string;
  clipCount: number;
  onSetNightBlend: (v: number) => void;
  onSelectPreset: (presetId: string) => void;
  onSetPixelUpscale: (upscale: number | null) => void;
  onToggleDragMode: () => void;
  onToggleTour: () => void;
  onResetCam: () => void;
  onSetSubframeSmooth: (v: boolean) => void;
  onSetClipMorph: (v: boolean) => void;
  onSetMorphOnSwitch: (v: boolean) => void;
  onSetMorphStyle: (style: number) => void;
  onSetDurationMs: (ms: number) => void;
  onSetArcStrength: (v: number) => void;
  onTriggerShatter: () => void;
  onTriggerImplode: () => void;
  onSetDeformAmount: (v: number) => void;
  onCurveChange: (c: CubicBezierCurve) => void;
  onReplayMorph: () => void;
  onOpenClipPicker: () => void;
  transparentBg: boolean;
  spriteLighting: number;
  parallaxStrength: number;
  dofStrength: number;
  onSetTransparentBg: (v: boolean) => void;
  onSetSpriteLighting: (v: number) => void;
  onSetParallaxStrength: (v: number) => void;
  onSetDofStrength: (v: number) => void;
  agentState: VoxletAgentState;
  audioLevel: number;
  secondaryMotionEnabled: boolean;
  lastEmotion: string | null;
  stateMachinePreset: AgentStateMachinePresetId;
  stateMachineActive: boolean;
  onSetAgentState: (state: VoxletAgentState) => void;
  onTriggerEmotion: (emotion: string) => void;
  onSendSpeechBubble: (text: string) => void;
  onSetAudioLevel: (level: number) => void;
  onSetSecondaryMotionEnabled: (enabled: boolean) => void;
  onSelectStateMachinePreset: (preset: AgentStateMachinePresetId) => void;
  onApplyStateMachine: (preset: AgentStateMachinePresetId, active: boolean) => void;
}

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  activeTab,
  onChangeTab,
  selectedAsset,
  nightBlend,
  dragMode,
  tourPlaying,
  activePresetId,
  pixelUpscale,
  pixelUpscaleOverridden,
  subframeSmooth,
  clipMorph,
  morphOnSwitch,
  morphStyle,
  durationMs,
  arcStrength,
  effectMode,
  deformAmount,
  curve,
  playheadT,
  activeClipId,
  clipCount,
  onSetNightBlend,
  onSelectPreset,
  onSetPixelUpscale,
  onToggleDragMode,
  onToggleTour,
  onResetCam,
  onSetSubframeSmooth,
  onSetClipMorph,
  onSetMorphOnSwitch,
  onSetMorphStyle,
  onSetDurationMs,
  onSetArcStrength,
  onTriggerShatter,
  onTriggerImplode,
  onSetDeformAmount,
  onCurveChange,
  onReplayMorph,
  onOpenClipPicker,
  transparentBg,
  spriteLighting,
  parallaxStrength,
  dofStrength,
  onSetTransparentBg,
  onSetSpriteLighting,
  onSetParallaxStrength,
  onSetDofStrength,
  agentState,
  audioLevel,
  secondaryMotionEnabled,
  lastEmotion,
  stateMachinePreset,
  stateMachineActive,
  onSetAgentState,
  onTriggerEmotion,
  onSendSpeechBubble,
  onSetAudioLevel,
  onSetSecondaryMotionEnabled,
  onSelectStateMachinePreset,
  onApplyStateMachine,
}) => {
  const [bubbleDraft, setBubbleDraft] = useState('');

  return (
  <aside
    aria-label="Right inspector"
    style={{
      background: '#111620',
      overflow: 'hidden',
      minHeight: 0,
      display: 'flex',
      flexDirection: 'column',
      fontSize: 12,
    }}
  >
    <div
      role="tablist"
      aria-label="Inspector tabs"
      style={{
        display: 'grid',
        gridTemplateColumns: 'repeat(3, 1fr)',
        borderBottom: BORDER,
        flexShrink: 0,
        background: '#0e131d',
      }}
    >
      {INSPECTOR_TABS.map((tab) => {
        const active = activeTab === tab.id;
        return (
          <button
            key={tab.id}
            role="tab"
            aria-selected={active}
            onClick={() => onChangeTab(tab.id)}
            style={{
              background: active ? '#152236' : 'transparent',
              color: active ? '#7dd3fc' : '#64748b',
              border: 'none',
              borderBottom: `2px solid ${active ? '#38bdf8' : 'transparent'}`,
              padding: '8px 4px',
              fontSize: 10,
              fontFamily: MONO,
              fontWeight: active ? 600 : 500,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
            }}
          >
            {tab.label}
          </button>
        );
      })}
    </div>

    <div
      style={{
        flex: 1,
        minHeight: 0,
        overflowY: 'auto',
        overflowX: 'hidden',
        display: 'flex',
        flexDirection: 'column',
      }}
    >
      {activeTab === 'scene' && (
        <>
          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>Stage &amp; Lighting · 光影</div>
            <div style={{ display: 'grid', gap: 8, fontFamily: MONO, fontSize: 11 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 5 }}>
                <button
                  onClick={() => onSetNightBlend(0)}
                  style={{
                    background: nightBlend < 0.5 ? '#172740' : '#141a26',
                    color: nightBlend < 0.5 ? '#fde68a' : '#94a3b8',
                    border: `1px solid ${nightBlend < 0.5 ? '#f59e0b' : '#232d3f'}`,
                    borderRadius: 3,
                    padding: '5px 8px',
                    fontSize: 10.5,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  Day
                </button>
                <button
                  onClick={() => onSetNightBlend(1)}
                  style={{
                    background: nightBlend >= 0.5 ? '#172740' : '#141a26',
                    color: nightBlend >= 0.5 ? '#93c5fd' : '#94a3b8',
                    border: `1px solid ${nightBlend >= 0.5 ? '#38bdf8' : '#232d3f'}`,
                    borderRadius: 3,
                    padding: '5px 8px',
                    fontSize: 10.5,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  Night
                </button>
              </div>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Night Blend</span>
                  <span style={{ color: '#e2e8f0' }}>{Math.round(nightBlend * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.02}
                  value={nightBlend}
                  onChange={(e) => onSetNightBlend(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Runtime Pixel Grid</span>
                  <span style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                    <span style={{ color: '#7dd3fc' }}>{pixelUpscale}×</span>
                    {pixelUpscaleOverridden && (
                      <button
                        onClick={() => onSetPixelUpscale(null)}
                        style={{
                          background: '#171e2b',
                          color: '#94a3b8',
                          border: BORDER,
                          borderRadius: 2,
                          fontSize: 9,
                          padding: '1px 4px',
                          fontFamily: MONO,
                          cursor: 'pointer',
                        }}
                      >
                        Auto
                      </button>
                    )}
                  </span>
                </div>
                <input
                  type="range"
                  min={1}
                  max={6}
                  step={1}
                  value={pixelUpscale}
                  onChange={(e) => onSetPixelUpscale(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 9, color: '#64748b' }}>
                  <span>1× Fine</span>
                  <span>6× Retro Chunky</span>
                </div>
              </div>
            </div>
          </div>

          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>HD-2D Look</div>
            <div style={{ display: 'grid', gap: 7, fontFamily: MONO, fontSize: 11 }}>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Sprite Lighting</span>
                  <span style={{ color: '#e2e8f0' }}>{Math.round(spriteLighting * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.02}
                  value={spriteLighting}
                  onChange={(e) => onSetSpriteLighting(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Parallax Depth</span>
                  <span style={{ color: '#e2e8f0' }}>{Math.round(parallaxStrength * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.02}
                  value={parallaxStrength}
                  onChange={(e) => onSetParallaxStrength(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Tilt-Shift DoF</span>
                  <span style={{ color: '#e2e8f0' }}>{Math.round(dofStrength * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.02}
                  value={dofStrength}
                  onChange={(e) => onSetDofStrength(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span style={{ color: '#cbd5e1' }}>Transparent BG</span>
                <input
                  type="checkbox"
                  checked={transparentBg}
                  onChange={(e) => onSetTransparentBg(e.target.checked)}
                />
              </label>
            </div>
          </div>

          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>Camera Presets · 机位</div>
            {selectedAsset.cameraPresets && selectedAsset.cameraPresets.length > 0 ? (
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 5 }}>
                {selectedAsset.cameraPresets.map((preset) => {
                  const active = activePresetId === preset.id;
                  return (
                    <button
                      key={preset.id}
                      onClick={() => onSelectPreset(preset.id)}
                      style={{
                        background: active ? '#172740' : '#141a26',
                        color: active ? '#7dd3fc' : '#cbd5e1',
                        border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
                        borderRadius: 3,
                        padding: '5px 6px',
                        fontSize: 10,
                        fontFamily: MONO,
                        cursor: 'pointer',
                      }}
                    >
                      {preset.label}
                    </button>
                  );
                })}
              </div>
            ) : (
              <div style={{ fontSize: 10, fontFamily: MONO, color: '#64748b', lineHeight: 1.45 }}>
                2D 默认正交取景，可在视口拖拽或滚轮缩放查看像素细节。
              </div>
            )}
          </div>

          <div style={{ ...panelSectionStyle, borderBottom: 'none' }}>
            <div style={sectionTitleStyle}>Viewport Controls · 视角</div>
            <div style={{ display: 'grid', gap: 6 }}>
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: selectedAsset.category === '3d-voxel' ? '1fr 1fr' : '1fr',
                  gap: 5,
                }}
              >
                <button
                  onClick={onToggleDragMode}
                  style={{
                    background: dragMode === 'orbit' ? '#172740' : '#141a26',
                    color: dragMode === 'orbit' ? '#7dd3fc' : '#cbd5e1',
                    border: `1px solid ${dragMode === 'orbit' ? '#38bdf8' : '#232d3f'}`,
                    borderRadius: 3,
                    padding: '5px 8px',
                    fontSize: 10,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  Drag: {dragMode === 'orbit' ? 'Orbit' : 'Pan'}
                </button>
                {selectedAsset.category === '3d-voxel' && (
                  <button
                    onClick={onToggleTour}
                    style={{
                      background: tourPlaying ? '#172740' : '#141a26',
                      color: tourPlaying ? '#fbbf24' : '#cbd5e1',
                      border: `1px solid ${tourPlaying ? '#f59e0b' : '#232d3f'}`,
                      borderRadius: 3,
                      padding: '5px 8px',
                      fontSize: 10,
                      fontFamily: MONO,
                      cursor: 'pointer',
                    }}
                  >
                    {tourPlaying ? '■ Stop Tour' : '▶ Auto Tour'}
                  </button>
                )}
              </div>
              <button
                onClick={onResetCam}
                style={{
                  background: '#141a26',
                  color: '#cbd5e1',
                  border: BORDER,
                  borderRadius: 3,
                  padding: '5px 8px',
                  fontSize: 10,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                Reset Camera (R)
              </button>
              <div style={{ fontSize: 9.5, fontFamily: MONO, color: '#64748b', textAlign: 'center', marginTop: 2 }}>
                WASD Pan · Q/E Orbit · R Reset · C Clips
              </div>
            </div>
          </div>
        </>
      )}

      {activeTab === 'motion' && (
        <>
          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>Pixel Flow &amp; Morph</div>
            <div style={{ display: 'grid', gap: 7, fontSize: 11, fontFamily: MONO }}>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span style={{ color: '#cbd5e1' }}>Sub-frame Pixel Flow</span>
                <input
                  type="checkbox"
                  checked={subframeSmooth}
                  onChange={(e) => onSetSubframeSmooth(e.target.checked)}
                />
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span style={{ color: '#cbd5e1' }}>Cross-Clip Pixel Morph</span>
                <input
                  type="checkbox"
                  checked={clipMorph}
                  onChange={(e) => onSetClipMorph(e.target.checked)}
                />
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span style={{ color: '#cbd5e1' }}>Cross-Form Morph on Switch</span>
                <input
                  type="checkbox"
                  checked={morphOnSwitch}
                  onChange={(e) => onSetMorphOnSwitch(e.target.checked)}
                />
              </label>
              <div style={{ opacity: morphOnSwitch ? 1 : 0.45 }}>
                <div style={{ color: '#94a3b8', marginBottom: 3, fontSize: 10 }}>Morph Style</div>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                  {([
                    [0, 'Flow'],
                    [1, 'Vortex'],
                    [2, 'Reform'],
                  ] as const).map(([styleVal, label]) => {
                    const active = morphStyle === styleVal;
                    return (
                      <button
                        key={styleVal}
                        disabled={!morphOnSwitch}
                        onClick={() => onSetMorphStyle(styleVal)}
                        style={{
                          background: active ? '#172740' : '#141a26',
                          color: active ? '#7dd3fc' : '#94a3b8',
                          border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
                          borderRadius: 3,
                          padding: '4px 4px',
                          fontSize: 10,
                          fontFamily: MONO,
                          cursor: morphOnSwitch ? 'pointer' : 'not-allowed',
                        }}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Duration</span>
                  <span style={{ color: '#e2e8f0' }}>{durationMs} ms</span>
                </div>
                <input
                  type="range"
                  min={150}
                  max={1200}
                  step={10}
                  value={durationMs}
                  onChange={(e) => onSetDurationMs(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>

              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>3D Arc Depth</span>
                  <span style={{ color: '#e2e8f0' }}>{arcStrength.toFixed(2)}</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.02}
                  value={arcStrength}
                  onChange={(e) => onSetArcStrength(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>
            </div>
          </div>

          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>Pixel Agent</div>
            <div style={{ display: 'grid', gap: 8, fontFamily: MONO, fontSize: 10.5 }}>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                {AGENT_STATE_OPTIONS.map((opt) => {
                  const active = agentState === opt.id;
                  return (
                    <button
                      key={opt.id}
                      onClick={() => onSetAgentState(opt.id)}
                      style={{
                        background: active ? '#172740' : '#141a26',
                        color: active ? '#7dd3fc' : '#94a3b8',
                        border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
                        borderRadius: 3,
                        padding: '3px 7px',
                        fontSize: 9.5,
                        fontFamily: MONO,
                        cursor: 'pointer',
                      }}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>

              <div>
                <div style={{ color: '#94a3b8', fontSize: 9.5, marginBottom: 4 }}>Emotion Burst</div>
                <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                  {EMOTION_BURST_OPTIONS.map((opt) => {
                    const active = lastEmotion === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => onTriggerEmotion(opt.id)}
                        style={{
                          background: active ? '#2b1b38' : '#141a26',
                          color: active ? '#f5d0fe' : '#cbd5e1',
                          border: `1px solid ${active ? '#e879f9' : '#232d3f'}`,
                          borderRadius: 3,
                          padding: '3px 6px',
                          fontSize: 9.5,
                          fontFamily: MONO,
                          cursor: 'pointer',
                        }}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  const trimmed = bubbleDraft.trim();
                  if (!trimmed) return;
                  onSendSpeechBubble(trimmed);
                  setBubbleDraft('');
                }}
                style={{ display: 'flex', gap: 4 }}
              >
                <input
                  type="text"
                  placeholder="Speech bubble text..."
                  value={bubbleDraft}
                  onChange={(e) => setBubbleDraft(e.target.value)}
                  style={{
                    flex: 1,
                    minWidth: 0,
                    background: '#0b0e14',
                    color: '#e2e8f0',
                    border: BORDER,
                    borderRadius: 3,
                    padding: '4px 6px',
                    fontSize: 10,
                    fontFamily: MONO,
                  }}
                />
                <button
                  type="submit"
                  style={{
                    background: '#16304c',
                    color: '#7dd3fc',
                    border: '1px solid #38bdf8',
                    borderRadius: 3,
                    padding: '4px 8px',
                    fontSize: 10,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  Send
                </button>
              </form>

              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Audio Lip-Sync</span>
                  <span style={{ color: '#e2e8f0' }}>{Math.round(audioLevel * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.02}
                  value={audioLevel}
                  onChange={(e) => onSetAudioLevel(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>

              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span style={{ color: '#cbd5e1' }}>Secondary Motion</span>
                <input
                  type="checkbox"
                  checked={secondaryMotionEnabled}
                  onChange={(e) => onSetSecondaryMotionEnabled(e.target.checked)}
                />
              </label>

              <div
                style={{
                  borderTop: BORDER,
                  paddingTop: 7,
                  display: 'grid',
                  gap: 5,
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <span style={{ color: '#94a3b8', fontSize: 9.5 }}>State Machine Rules</span>
                  <span
                    style={{
                      fontSize: 9,
                      color: stateMachineActive ? '#4ade80' : '#64748b',
                    }}
                  >
                    {stateMachineActive ? `Active · ${stateMachinePreset}` : 'Default'}
                  </span>
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                  {STATE_MACHINE_PRESETS.map((preset) => {
                    const selected = stateMachinePreset === preset.id;
                    return (
                      <button
                        key={preset.id}
                        type="button"
                        onClick={() => onSelectStateMachinePreset(preset.id)}
                        style={{
                          background: selected ? '#172740' : '#141a26',
                          color: selected ? '#7dd3fc' : '#94a3b8',
                          border: `1px solid ${selected ? '#38bdf8' : '#232d3f'}`,
                          borderRadius: 3,
                          padding: '3px 4px',
                          fontSize: 9.5,
                          fontFamily: MONO,
                          cursor: 'pointer',
                        }}
                      >
                        {preset.label}
                      </button>
                    );
                  })}
                </div>
                <button
                  type="button"
                  onClick={() => onApplyStateMachine(stateMachinePreset, !stateMachineActive)}
                  style={{
                    background: stateMachineActive ? '#122620' : '#16304c',
                    color: stateMachineActive ? '#86efac' : '#7dd3fc',
                    border: `1px solid ${stateMachineActive ? '#22c55e' : '#38bdf8'}`,
                    borderRadius: 3,
                    padding: '4px 8px',
                    fontSize: 10,
                    fontFamily: MONO,
                    fontWeight: 600,
                    cursor: 'pointer',
                  }}
                >
                  {stateMachineActive ? '✓ State Machine Active (Toggle Off)' : 'Apply State Machine'}
                </button>
              </div>
            </div>
          </div>

          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>GPU Pixel Deformers</div>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6, marginBottom: 8 }}>
              <button
                onClick={onTriggerShatter}
                style={{
                  background: '#171e2b',
                  color: '#fdba74',
                  border: '1px solid #5c3720',
                  borderRadius: 3,
                  padding: '5px 8px',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                Pixel Shatter
              </button>
              <button
                onClick={onTriggerImplode}
                style={{
                  background: '#171e2b',
                  color: '#93c5fd',
                  border: '1px solid #28456e',
                  borderRadius: 3,
                  padding: '5px 8px',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                Singularity
              </button>
            </div>
            <div style={{ fontFamily: MONO, fontSize: 11 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', color: '#94a3b8', marginBottom: 2 }}>
                <span>Manual ({effectMode})</span>
                <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <span style={{ color: '#e2e8f0' }}>{Math.round(deformAmount * 100)}%</span>
                  {deformAmount > 0 && (
                    <button
                      onClick={() => onSetDeformAmount(0)}
                      style={{
                        background: '#171e2b',
                        color: '#94a3b8',
                        border: BORDER,
                        borderRadius: 2,
                        fontSize: 9,
                        padding: '1px 4px',
                        cursor: 'pointer',
                      }}
                    >
                      Reset
                    </button>
                  )}
                </span>
              </div>
              <input
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={deformAmount}
                onChange={(e) => onSetDeformAmount(Number(e.target.value))}
                style={{ width: '100%' }}
              />
            </div>
          </div>

          {clipCount > 0 && (
            <div style={{ ...panelSectionStyle, borderBottom: 'none' }}>
              <div style={sectionTitleStyle}>Action Clip · 动作切换</div>
              <button
                onClick={onOpenClipPicker}
                style={{
                  width: '100%',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  background: '#141a26',
                  color: '#e0f2fe',
                  border: '1px solid #2e4b6e',
                  borderRadius: 4,
                  padding: '6px 9px',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                <span>Clip: {activeClipId}</span>
                <span style={{ color: '#7dd3fc', fontSize: 9.5 }}>
                  Switch ({clipCount}) ▾
                </span>
              </button>
            </div>
          )}
        </>
      )}

      {activeTab === 'curve' && (
        <div style={{ ...panelSectionStyle, borderBottom: 'none', padding: '12px' }}>
          <div style={sectionTitleStyle}>Easing Curve · 缓动曲线</div>
          <CurveEditor
            compact
            value={curve}
            onChange={onCurveChange}
            playheadT={playheadT}
            onReplayMorph={onReplayMorph}
          />
        </div>
      )}
    </div>
  </aside>
  );
};
