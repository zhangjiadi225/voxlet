import React, { useEffect, useState } from 'react';
import type { VoxletAgentState, VoxletPlaybackTelemetry } from '@voxlet/web';
import {
  INSPECTOR_TABS,
  type InspectorTabId,
  type StudioAsset,
} from '../../registries';
import { BORDER, MONO, panelSectionStyle, sectionTitleStyle } from '../../shared';
import type { ClipPickerItem } from '../viewport';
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
  prevClipId: string;
  clips: ClipPickerItem[];
  telemetry: VoxletPlaybackTelemetry | null;
  actionsShowcaseActive: boolean;
  agentShowcaseActive?: boolean;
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
  onSelectClip: (clipId: string) => void;
  onToggleActionsShowcase: () => void;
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
  prevClipId,
  clips,
  telemetry,
  actionsShowcaseActive,
  agentShowcaseActive = false,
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
  onSelectClip,
  onToggleActionsShowcase,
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
  const [agentOpen, setAgentOpen] = useState(true);

  useEffect(() => {
    if (agentShowcaseActive) setAgentOpen(true);
  }, [agentShowcaseActive]);

  const isMorphBlending = Boolean(telemetry?.morphActive);
  const blendPct = Math.round(Math.max(0, Math.min(1, telemetry?.frameBlend ?? 0)) * 100);
  const hasTransitioned = Boolean(prevClipId && prevClipId !== activeClipId);
  const blendToClip = isMorphBlending && telemetry?.clipId ? telemetry.clipId : activeClipId;
  const blendFromClip = hasTransitioned
    ? prevClipId
    : clips.find((c) => c.id !== blendToClip)?.id ?? 'prev';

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
          {/* Section 1 — Multi-Action Transition · 多动作与衔接 */}
          <div style={{ ...panelSectionStyle, padding: '8px 11px' }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 6,
                marginBottom: 6,
              }}
            >
              <div style={{ ...sectionTitleStyle, marginBottom: 0 }}>
                Multi-Action Transition · 多动作与衔接
              </div>
              <button
                type="button"
                onClick={onToggleActionsShowcase}
                title={
                  actionsShowcaseActive
                    ? '停止多动作连播衔接秀'
                    : clips.length >= 2
                      ? '在当前素材上演示多动作平滑衔接 + 粒子炸开/归于一点'
                      : '切换至多动作角色并演示平滑衔接 + 粒子炸开/归于一点'
                }
                style={{
                  background: actionsShowcaseActive ? '#2a161c' : '#142b44',
                  color: actionsShowcaseActive ? '#fca5a5' : '#7dd3fc',
                  border: `1px solid ${actionsShowcaseActive ? '#be123c' : '#38bdf8'}`,
                  borderRadius: 3,
                  padding: '2px 6px',
                  fontSize: 9.5,
                  fontFamily: MONO,
                  fontWeight: 600,
                  cursor: 'pointer',
                  whiteSpace: 'nowrap',
                  flexShrink: 0,
                }}
              >
                {actionsShowcaseActive ? '■ 停止' : '▶ 连播衔接'}
              </button>
            </div>

            {clips.length > 0 ? (
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, marginBottom: 6 }}>
                {clips.map((clip) => {
                  const active = activeClipId === clip.id;
                  const outgoing = isMorphBlending && prevClipId === clip.id && !active;
                  return (
                    <button
                      key={clip.id}
                      type="button"
                      onClick={() => onSelectClip(clip.id)}
                      title={`${clip.label} (${clip.frames}f)`}
                      style={{
                        background: active ? '#17304d' : outgoing ? '#1b2638' : '#141a26',
                        color: active ? '#e0f2fe' : outgoing ? '#bae6fd' : '#94a3b8',
                        border: `1px ${outgoing ? 'dashed' : 'solid'} ${
                          active ? '#38bdf8' : outgoing ? '#38bdf8' : '#232d3f'
                        }`,
                        borderRadius: 3,
                        padding: '3px 6px',
                        fontSize: 9.5,
                        fontFamily: MONO,
                        fontWeight: active ? 600 : 500,
                        cursor: 'pointer',
                        lineHeight: 1.25,
                      }}
                    >
                      {clip.id}
                    </button>
                  );
                })}
              </div>
            ) : (
              <div
                style={{
                  fontSize: 9.5,
                  fontFamily: MONO,
                  color: '#64748b',
                  marginBottom: 6,
                  lineHeight: 1.4,
                }}
              >
                当前为静态/宏观场景（无动作切片）· 点击右上 ▶ 连播衔接 可体验多动作平滑过渡
              </div>
            )}

            {/* Live Cross-Clip Blending status indicator */}
            <div
              style={{
                background: isMorphBlending ? '#0d2238' : '#0d121b',
                border: `1px solid ${
                  isMorphBlending ? '#38bdf8' : hasTransitioned && clipMorph ? '#26425f' : '#232d3f'
                }`,
                borderRadius: 4,
                padding: '5px 7px',
                marginBottom: 7,
                fontFamily: MONO,
                fontSize: 9.5,
              }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 6,
                  marginBottom: 4,
                }}
              >
                {isMorphBlending ? (
                  <>
                    <span
                      style={{
                        color: '#e0f2fe',
                        fontWeight: 600,
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                      }}
                    >
                      <span style={{ color: '#38bdf8', marginRight: 4 }}>●</span>
                      {blendFromClip} ──▶ {blendToClip}
                    </span>
                    <span style={{ color: '#7dd3fc', fontWeight: 700, flexShrink: 0 }}>
                      {blendPct}%
                    </span>
                  </>
                ) : hasTransitioned && clipMorph ? (
                  <>
                    <span
                      style={{
                        color: '#bae6fd',
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                      }}
                    >
                      {prevClipId} ──▶ {activeClipId}
                    </span>
                    <span style={{ color: '#64748b', flexShrink: 0 }}>
                      100% · {durationMs}ms
                    </span>
                  </>
                ) : (
                  <>
                    <span style={{ color: '#94a3b8' }}>
                      Cross-Clip Morph: {clipMorph ? 'Ready' : 'Off'}
                    </span>
                    <span style={{ color: '#64748b', flexShrink: 0 }}>{durationMs}ms</span>
                  </>
                )}
              </div>
              <div
                style={{
                  height: 3,
                  borderRadius: 2,
                  background: '#172030',
                  overflow: 'hidden',
                }}
              >
                <div
                  style={{
                    height: '100%',
                    width: isMorphBlending
                      ? `${blendPct}%`
                      : hasTransitioned && clipMorph
                        ? '100%'
                        : '0%',
                    background: isMorphBlending
                      ? 'linear-gradient(90deg, #38bdf8 0%, #22d3ee 100%)'
                      : '#2b557a',
                    transition: isMorphBlending ? 'width 45ms linear' : 'width 180ms ease',
                  }}
                />
              </div>
            </div>

            <div style={{ display: 'grid', gap: 5, fontSize: 10.5, fontFamily: MONO }}>
              <label
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  cursor: 'pointer',
                }}
              >
                <span style={{ color: '#cbd5e1' }}>Cross-Clip Pixel Morph</span>
                <input
                  type="checkbox"
                  checked={clipMorph}
                  onChange={(e) => onSetClipMorph(e.target.checked)}
                />
              </label>
              <label
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  cursor: 'pointer',
                }}
              >
                <span style={{ color: '#cbd5e1' }}>Sub-frame Pixel Flow</span>
                <input
                  type="checkbox"
                  checked={subframeSmooth}
                  onChange={(e) => onSetSubframeSmooth(e.target.checked)}
                />
              </label>
              <div>
                <div
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    color: '#94a3b8',
                    marginBottom: 1,
                    fontSize: 10,
                  }}
                >
                  <span>Transition Duration</span>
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
            </div>
          </div>

          {/* Section 2 — Particle FX · 粒子炸开 / 归于一点 */}
          <div style={{ ...panelSectionStyle, padding: '8px 11px' }}>
            <div style={{ ...sectionTitleStyle, marginBottom: 4 }}>
              Particle FX · 粒子炸开 / 归于一点
            </div>
            <div style={{ marginBottom: 7 }}>
              <span
                style={{
                  display: 'inline-block',
                  fontSize: 9,
                  fontFamily: MONO,
                  color: '#7dd3fc',
                  background: '#102033',
                  border: '1px solid #234569',
                  borderRadius: 3,
                  padding: '1px 6px',
                  letterSpacing: '0.03em',
                }}
              >
                All 2D / 2.5D / 3D Assets
              </span>
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6, marginBottom: 7 }}>
              <button
                type="button"
                onClick={onTriggerShatter}
                style={{
                  background: 'linear-gradient(180deg, #331e12 0%, #22140c 100%)',
                  color: '#fdba74',
                  border: '1px solid #ea580c',
                  borderRadius: 4,
                  padding: '6px 8px',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  fontWeight: 600,
                  cursor: 'pointer',
                  boxShadow:
                    effectMode === 'shatter' && deformAmount > 0
                      ? '0 0 8px rgba(251, 146, 60, 0.35)'
                      : 'none',
                }}
              >
                💥 粒子炸开
              </button>
              <button
                type="button"
                onClick={onTriggerImplode}
                style={{
                  background: 'linear-gradient(180deg, #112842 0%, #0d1d30 100%)',
                  color: '#93c5fd',
                  border: '1px solid #38bdf8',
                  borderRadius: 4,
                  padding: '6px 8px',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  fontWeight: 600,
                  cursor: 'pointer',
                  boxShadow:
                    effectMode === 'implode' && deformAmount > 0
                      ? '0 0 8px rgba(56, 189, 248, 0.35)'
                      : 'none',
                }}
              >
                🌀 归于一点
              </button>
            </div>
            <div style={{ fontFamily: MONO, fontSize: 10.5 }}>
              <div
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  color: '#94a3b8',
                  marginBottom: 1,
                }}
              >
                <span>Manual ({effectMode === 'implode' ? '归于一点' : '粒子炸开'})</span>
                <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <span style={{ color: '#e2e8f0' }}>{Math.round(deformAmount * 100)}%</span>
                  {deformAmount > 0 && (
                    <button
                      type="button"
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

          {/* Section 3 — Cross-Form Morph · 跨形态变身 */}
          <div style={{ ...panelSectionStyle, padding: '8px 11px' }}>
            <div style={{ ...sectionTitleStyle, marginBottom: 6 }}>
              Cross-Form Morph · 跨形态变身
            </div>
            <div style={{ display: 'grid', gap: 6, fontSize: 10.5, fontFamily: MONO }}>
              <label
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  cursor: 'pointer',
                }}
              >
                <span style={{ color: '#cbd5e1' }}>Cross-Form Morph on Switch</span>
                <input
                  type="checkbox"
                  checked={morphOnSwitch}
                  onChange={(e) => onSetMorphOnSwitch(e.target.checked)}
                />
              </label>
              <div style={{ opacity: morphOnSwitch ? 1 : 0.45 }}>
                <div style={{ color: '#94a3b8', marginBottom: 3, fontSize: 9.5 }}>Morph Style</div>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                  {(
                    [
                      [0, 'Flow'],
                      [1, 'Vortex'],
                      [2, 'Reform'],
                    ] as const
                  ).map(([styleVal, label]) => {
                    const active = morphStyle === styleVal;
                    return (
                      <button
                        key={styleVal}
                        type="button"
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
                <div
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    color: '#94a3b8',
                    marginBottom: 1,
                    fontSize: 10,
                  }}
                >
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

          {/* Section 4 — Pixel Agent · 智能体行为 */}
          <div
            id="voxlet-pixel-agent-section"
            style={{ ...panelSectionStyle, borderBottom: 'none', padding: '8px 11px' }}
          >
            <button
              type="button"
              onClick={() => setAgentOpen((open) => !open)}
              aria-expanded={agentOpen}
              style={{
                width: '100%',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                background: 'transparent',
                border: 'none',
                padding: 0,
                marginBottom: agentOpen ? 7 : 0,
                cursor: 'pointer',
              }}
            >
              <span style={{ ...sectionTitleStyle, marginBottom: 0 }}>
                Pixel Agent · 智能体行为
              </span>
              <span style={{ fontSize: 10, fontFamily: MONO, color: '#64748b' }}>
                {agentOpen ? '▾' : '▸'}
              </span>
            </button>
            {agentOpen && (
              <div style={{ display: 'grid', gap: 8, fontFamily: MONO, fontSize: 10.5 }}>
                <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                  {AGENT_STATE_OPTIONS.map((opt) => {
                    const active = agentState === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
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
                  <div style={{ color: '#94a3b8', fontSize: 9.5, marginBottom: 4 }}>
                    Emotion Burst
                  </div>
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
                  <div
                    style={{
                      display: 'flex',
                      justifyContent: 'space-between',
                      color: '#94a3b8',
                      marginBottom: 2,
                    }}
                  >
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

                <label
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    cursor: 'pointer',
                  }}
                >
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
                  <div
                    style={{
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'center',
                    }}
                  >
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
                    {stateMachineActive
                      ? '✓ State Machine Active (Toggle Off)'
                      : 'Apply State Machine'}
                  </button>
                </div>
              </div>
            )}
          </div>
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
