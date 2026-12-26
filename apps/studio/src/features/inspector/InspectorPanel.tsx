import React, { useEffect, useState } from 'react';
import type {
  VoxletAgentState,
  VoxletPlaybackTelemetry,
  VoxletSocketMeta,
} from '@voxlet/web';
import {
  INSPECTOR_TABS,
  AGENT_STATE_OPTIONS,
  EMOTION_BURST_OPTIONS,
  type InspectorTabId,
  type StudioAsset,
} from '../../registries';
import {
  BORDER,
  COLORS,
  IconBot,
  IconBurst,
  IconCheck,
  IconChevronDown,
  IconConverge,
  IconHand,
  IconMoon,
  IconOrbit,
  IconPlay,
  IconReset,
  IconShuffle,
  IconSocket,
  IconStop,
  IconSun,
  SANS,
  SegmentedControl,
  Slider,
  Switch,
  cardTitleStyle,
  localizePresetLabel,
  useI18n,
} from '../../shared';
import type { ClipPickerItem } from '../viewport';
import { CurveEditor, type CubicBezierCurve } from './CurveEditor';

export type AgentStateMachinePresetId = 'standard' | 'expressive' | 'calm';

const STATE_MACHINE_PRESETS: readonly { value: AgentStateMachinePresetId; label: string; labelZh: string }[] = [
  { value: 'standard', label: 'Standard', labelZh: '标准' },
  { value: 'expressive', label: 'Expressive', labelZh: '灵动' },
  { value: 'calm', label: 'Calm', labelZh: '静谧' },
];

export interface InspectorPanelProps {
  authoring: React.ReactNode;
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
  sockets?: VoxletSocketMeta[];
  socketSelections?: Record<string, string | null>;
  onSetSocketPart?: (socketId: string, partId: string | null) => void;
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
  onMorphNext: () => void;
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
  surfelPoints?: number;
  surfelVramBytes?: number;
  surfelOutline?: boolean;
  surfelLodBias?: number;
  surfelComputeSkin?: boolean;
  onSetSurfelOutline?: (v: boolean) => void;
  onSetSurfelLodBias?: (v: number) => void;
  onSetSurfelComputeSkin?: (v: boolean) => void;
  agentState: VoxletAgentState;
  audioLevel: number;
  secondaryMotionEnabled: boolean;
  lastEmotion: string | null;
  stateMachinePreset: AgentStateMachinePresetId;
  stateMachineActive: boolean;
  onPoke: (dx: number, impulse: boolean) => void;
  onSetAgentParam: (name: string, value: number) => void;
  onSetAgentState: (state: VoxletAgentState) => void;
  onTriggerEmotion: (emotion: string) => void;
  onSendSpeechBubble: (text: string) => void;
  onSetAudioLevel: (level: number) => void;
  onSetSecondaryMotionEnabled: (enabled: boolean) => void;
  onSelectStateMachinePreset: (preset: AgentStateMachinePresetId) => void;
  onApplyStateMachine: (preset: AgentStateMachinePresetId, active: boolean) => void;
}

const propRowStyle: React.CSSProperties = {
  display: 'flex',
  alignItems: 'center',
  justifyContent: 'space-between',
  gap: 8,
  minHeight: 22,
};

const propLabelStyle: React.CSSProperties = {
  fontSize: 11.5,
  color: COLORS.textSecondary,
};

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  authoring,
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
  sockets = [],
  socketSelections = {},
  onSetSocketPart,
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
  onMorphNext,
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
  surfelPoints = 0,
  surfelVramBytes = 0,
  surfelOutline = false,
  surfelLodBias = 1.0,
  surfelComputeSkin = false,
  onSetSurfelOutline,
  onSetSurfelLodBias,
  onSetSurfelComputeSkin,
  agentState,
  audioLevel,
  secondaryMotionEnabled,
  lastEmotion,
  stateMachinePreset,
  stateMachineActive,
  onPoke,
  onSetAgentParam,
  onSetAgentState,
  onTriggerEmotion,
  onSendSpeechBubble,
  onSetAudioLevel,
  onSetSecondaryMotionEnabled,
  onSelectStateMachinePreset,
  onApplyStateMachine,
}) => {
  const { lang, tr } = useI18n();
  const [bubbleDraft, setBubbleDraft] = useState('');
  const [agentOpen, setAgentOpen] = useState(false);

  useEffect(() => {
    if (agentShowcaseActive) setAgentOpen(true);
  }, [agentShowcaseActive]);

  const transition = telemetry?.transition;
  const isMorphBlending = Boolean(transition ?? telemetry?.morphActive);
  const blendPct = Math.round(Math.max(0, Math.min(1, transition?.weight ?? telemetry?.frameBlend ?? 0)) * 100);
  const hasTransitioned = Boolean(prevClipId && prevClipId !== activeClipId);
  const blendToClip = transition?.toClipId ?? telemetry?.resolvedClipId ?? activeClipId;
  const blendFromClip = transition?.fromClipId ?? (hasTransitioned ? prevClipId : '—');

  const pixelGridValue: 'auto' | 1 | 2 | 4 | null = !pixelUpscaleOverridden
    ? 'auto'
    : pixelUpscale === 1 || pixelUpscale === 2 || pixelUpscale === 4
      ? pixelUpscale
      : null;

  return (
    <aside
      aria-label={tr('Inspector', '属性检查器')}
      style={{
        background: COLORS.bgPanel,
        overflow: 'hidden',
        minHeight: 0,
        display: 'flex',
        flexDirection: 'column',
        fontFamily: SANS,
        userSelect: 'none',
      }}
    >
      {/* Top Apple Segmented Control */}
      <div
        style={{
          padding: '10px 12px 9px',
          borderBottom: BORDER,
          flexShrink: 0,
        }}
      >
        <SegmentedControl<InspectorTabId>
          fullWidth
          size="sm"
          ariaLabel={tr('Inspector sections', '检查器分类')}
          value={activeTab}
          onChange={onChangeTab}
          options={INSPECTOR_TABS.map((t) => ({ value: t.id, label: lang === 'zh' ? t.labelZh : t.label }))}
        />
      </div>

      {/* Scrollable Blender-style Property Cards */}
      <div
        style={{
          flex: 1,
          minHeight: 0,
          overflowY: 'auto',
          overflowX: 'hidden',
          padding: '10px 12px 14px',
          display: 'flex',
          flexDirection: 'column',
          gap: 10,
        }}
      >
        {authoring}
        {activeTab === 'motion' && (
          <>
            {/* Card 1: Actions & Chaining */}
            <section className="vx-card">
              <div style={propRowStyle}>
                <span style={cardTitleStyle}>{tr('Actions & Chaining', '动作与平滑衔接')}</span>
                <button
                  type="button"
                  className={actionsShowcaseActive ? 'vx-btn vx-btn-danger' : 'vx-btn'}
                  onClick={onToggleActionsShowcase}
                  title={
                    actionsShowcaseActive
                      ? tr('Stop action chaining showcase', '停止动作连播演示')
                      : clips.length >= 2
                        ? tr('Chain through actions with smooth transitions and particle VFX', '按顺序连播多段动作并展示粒子炸开/聚拢特效')
                        : tr('Switch to a multi-clip character and preview action chaining', '自动切换至多动作角色并演示连播衔接')
                  }
                  style={{
                    padding: '3px 8px',
                    fontSize: 11,
                    borderRadius: 6,
                  }}
                >
                  {actionsShowcaseActive ? (
                    <>
                      <IconStop size={11} />
                      <span>{tr('Stop', '停止')}</span>
                    </>
                  ) : (
                    <>
                      <IconPlay size={11} color={COLORS.accent} />
                      <span>{tr('Chain', '连播')}</span>
                    </>
                  )}
                </button>
              </div>

              {clips.length > 0 ? (
                <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5 }}>
                  {clips.map((clip) => {
                    const active = activeClipId === clip.id;
                    const outgoing = isMorphBlending && blendFromClip === clip.id && !active;
                    return (
                      <button
                        key={clip.id}
                        type="button"
                        className="vx-pill"
                        data-active={active ? 'true' : 'false'}
                        onClick={() => onSelectClip(clip.id)}
                        title={`${clip.label} (${clip.lengthLabel})`}
                        style={{
                          borderStyle: outgoing ? 'dashed' : 'solid',
                          borderColor: outgoing ? COLORS.accentBorder : undefined,
                          color: outgoing ? '#82c4ff' : undefined,
                        }}
                      >
                        {clip.id}
                      </button>
                    );
                  })}
                </div>
              ) : (
                <div style={{ fontSize: 11, color: COLORS.textTertiary, lineHeight: 1.45 }}>
                  {tr(
                    'No standalone action clips in this asset. Click "Chain" to preview multi-action transitions.',
                    '当前素材不含独立动作片段，点击右上角“连播”可预览多动作平滑衔接。'
                  )}
                </div>
              )}

              {/* Live Cross-Clip Blend Status Bar */}
              <div
                style={{
                  background: COLORS.bgTrough,
                  border: `1px solid ${isMorphBlending ? COLORS.accentBorder : 'rgba(255,255,255,0.06)'}`,
                  borderRadius: 8,
                  padding: '7px 9px',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 6,
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                  {isMorphBlending ? (
                    <>
                      <span
                        style={{
                          fontSize: 11,
                          fontWeight: 500,
                          color: COLORS.textPrimary,
                          whiteSpace: 'nowrap',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                        }}
                      >
                        {blendFromClip} → {blendToClip}
                      </span>
                      <span className="vx-num" style={{ fontSize: 10.5, fontWeight: 600, color: '#64B5FF', flexShrink: 0 }}>
                        {blendPct}%
                      </span>
                    </>
                  ) : hasTransitioned && clipMorph ? (
                    <>
                      <span
                        style={{
                          fontSize: 11,
                          color: COLORS.textSecondary,
                          whiteSpace: 'nowrap',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                        }}
                      >
                        {prevClipId} → {activeClipId}
                      </span>
                      <span className="vx-num" style={{ fontSize: 10, color: COLORS.textTertiary, flexShrink: 0 }}>
                        {durationMs} ms
                      </span>
                    </>
                  ) : (
                    <>
                      <span style={{ fontSize: 11, color: COLORS.textTertiary }}>
                        {clipMorph
                          ? tr('Cross-clip blend ready', '跨动作平滑衔接已就绪')
                          : tr('Cross-clip blend off', '跨动作衔接已关闭')}
                      </span>
                      <span className="vx-num" style={{ fontSize: 10, color: COLORS.textTertiary, flexShrink: 0 }}>
                        {durationMs} ms
                      </span>
                    </>
                  )}
                </div>

                <div
                  style={{
                    height: 3,
                    borderRadius: 999,
                    background: 'rgba(255, 255, 255, 0.08)',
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
                      background: isMorphBlending ? COLORS.accent : 'rgba(10, 132, 255, 0.45)',
                      borderRadius: 999,
                      transition: isMorphBlending ? 'width 45ms linear' : 'width 180ms ease',
                    }}
                  />
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('Cross-Clip Blend', '跨动作平滑过渡')}</span>
                  <Switch checked={clipMorph} onChange={onSetClipMorph} ariaLabel={tr('Cross-Clip Blend', '跨动作平滑过渡')} />
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div style={propRowStyle}>
                    <span style={propLabelStyle}>{tr('Blend Duration', '过渡时长')}</span>
                    <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                      {durationMs} ms
                    </span>
                  </div>
                  <Slider
                    min={150}
                    max={1200}
                    step={10}
                    value={durationMs}
                    onChange={onSetDurationMs}
                    ariaLabel={tr('Blend Duration', '过渡时长')}
                  />
                </div>

                <div
                  style={{
                    ...propRowStyle,
                    borderTop: BORDER,
                    paddingTop: 7,
                    opacity: subframeSmooth ? 1 : 0.78,
                  }}
                  title={tr(
                    'Optional intra-clip frame interpolation. Keep off for crisp discrete pixel art frames.',
                    '可选帧间微混叠，默认关闭以保持像素逐帧清晰锐利。'
                  )}
                >
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 1 }}>
                    <span style={{ fontSize: 11, color: COLORS.textTertiary }}>
                      {tr('Sub-frame Blend', '帧间微插值')}
                    </span>
                    <span style={{ fontSize: 9.5, color: COLORS.textTertiary, opacity: 0.78 }}>
                      {tr('Optional · off keeps frames crisp', '可选 · 默认关闭以保持像素清晰')}
                    </span>
                  </div>
                  <Switch
                    checked={subframeSmooth}
                    onChange={onSetSubframeSmooth}
                    ariaLabel={tr('Sub-frame Blend', '帧间微插值')}
                  />
                </div>
              </div>
            </section>

            {/* Card 2: Modular Sockets (shown when asset exposes rigid bone sockets) */}
            {sockets.length > 0 && (
              <section className="vx-card" aria-label={tr('Modular Sockets', '模块化挂点换装')}>
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                    <IconSocket size={13} color={COLORS.textSecondary} />
                    <span style={cardTitleStyle}>{tr('Modular Sockets', '模块化挂点')}</span>
                  </span>
                  <span
                    style={{
                      fontSize: 9.5,
                      color: COLORS.textTertiary,
                      background: COLORS.bgTrough,
                      border: BORDER,
                      borderRadius: 5,
                      padding: '2px 6px',
                      whiteSpace: 'nowrap',
                      flexShrink: 0,
                    }}
                  >
                    {tr('Rigid · Live Swap', '刚性挂接 · 实时切换')}
                  </span>
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 9 }}>
                  {sockets.map((socket, index) => {
                    const activePartId =
                      socket.id in socketSelections
                        ? socketSelections[socket.id]
                        : (socket.activePartId ?? null);
                    return (
                      <div
                        key={socket.id}
                        style={{
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 5,
                          borderTop: index > 0 ? BORDER : undefined,
                          paddingTop: index > 0 ? 8 : 0,
                        }}
                      >
                        <div
                          style={{
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'space-between',
                            gap: 6,
                            minWidth: 0,
                          }}
                        >
                          <span
                            style={{
                              fontSize: 11,
                              fontWeight: 500,
                              color: COLORS.textSecondary,
                              whiteSpace: 'nowrap',
                              overflow: 'hidden',
                              textOverflow: 'ellipsis',
                            }}
                          >
                            {socket.label}
                          </span>
                          <span
                            className="vx-num"
                            title={`${tr('Bone', '骨骼')}: ${socket.boneId}${socket.category ? ` · ${socket.category}` : ''}`}
                            style={{
                              fontSize: 9.5,
                              color: COLORS.textTertiary,
                              background: COLORS.bgTrough,
                              border: BORDER,
                              borderRadius: 4,
                              padding: '1px 5px',
                              whiteSpace: 'nowrap',
                              flexShrink: 0,
                            }}
                          >
                            {socket.boneId}
                          </span>
                        </div>

                        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5 }}>
                          <button
                            type="button"
                            className="vx-pill"
                            data-active={activePartId === null ? 'true' : 'false'}
                            aria-pressed={activePartId === null}
                            onClick={() => onSetSocketPart?.(socket.id, null)}
                            title={tr(`Detach ${socket.label} accessory`, `卸下 ${socket.label} 配件`)}
                          >
                            {tr('None', '无')}
                          </button>
                          {socket.options.map((opt) => {
                            const active = activePartId === opt.id;
                            return (
                              <button
                                key={opt.id}
                                type="button"
                                className="vx-pill"
                                data-active={active ? 'true' : 'false'}
                                aria-pressed={active}
                                onClick={() => onSetSocketPart?.(socket.id, opt.id)}
                                title={tr(`Attach ${opt.label} to ${socket.boneId}`, `将 ${opt.label} 挂载至 ${socket.boneId}`)}
                              >
                                {opt.label}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </section>
            )}

            {/* Card 3: Particle VFX (Visible above the fold!) */}
            <section className="vx-card">
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                <span style={cardTitleStyle}>{tr('Particle VFX', '粒子特效')}</span>
                <span
                  style={{
                    fontSize: 9.5,
                    color: COLORS.textTertiary,
                    background: COLORS.bgTrough,
                    border: BORDER,
                    borderRadius: 5,
                    padding: '2px 6px',
                  }}
                >
                  {tr('Universal · 2D / 2.5D / 3D', '全素材通用 · 2D / 2.5D / 3D')}
                </span>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 7 }}>
                <button
                  type="button"
                  className="vx-btn"
                  onClick={onTriggerShatter}
                  style={{
                    padding: '7px 8px',
                    borderColor:
                      effectMode === 'shatter' && deformAmount > 0
                        ? 'rgba(255, 159, 10, 0.5)'
                        : undefined,
                    background:
                      effectMode === 'shatter' && deformAmount > 0
                        ? 'rgba(255, 159, 10, 0.14)'
                        : undefined,
                  }}
                >
                  <IconBurst size={13} color={COLORS.amber} />
                  <span>{tr('Shatter', '粒子炸开')}</span>
                </button>

                <button
                  type="button"
                  className="vx-btn"
                  onClick={onTriggerImplode}
                  style={{
                    padding: '7px 8px',
                    borderColor:
                      effectMode === 'implode' && deformAmount > 0
                        ? 'rgba(100, 210, 255, 0.5)'
                        : undefined,
                    background:
                      effectMode === 'implode' && deformAmount > 0
                        ? 'rgba(100, 210, 255, 0.14)'
                        : undefined,
                  }}
                >
                  <IconConverge size={13} color={COLORS.ice} />
                  <span>{tr('Singularity', '归于一点')}</span>
                </button>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>
                    {tr('Manual Progress', '手动进度')} ·{' '}
                    {effectMode === 'implode' ? tr('Singularity', '归于一点') : tr('Shatter', '粒子炸开')}
                  </span>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                    <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                      {Math.round(deformAmount * 100)}%
                    </span>
                    {deformAmount > 0 && (
                      <button
                        type="button"
                        onClick={() => onSetDeformAmount(0)}
                        style={{
                          background: 'transparent',
                          border: 'none',
                          color: '#5AC8FA',
                          fontSize: 10.5,
                          fontWeight: 500,
                          padding: 0,
                          cursor: 'pointer',
                        }}
                      >
                        {tr('Reset', '还原')}
                      </button>
                    )}
                  </div>
                </div>
                <Slider
                  min={0}
                  max={1}
                  step={0.01}
                  value={deformAmount}
                  onChange={onSetDeformAmount}
                  ariaLabel={tr('Manual particle VFX progress', '粒子特效手动进度')}
                />
              </div>
            </section>

            {/* Card 3: Cross-Asset Morph */}
            <section className="vx-card">
              <span style={cardTitleStyle}>{tr('Cross-Asset Morph', '跨形象粒子变形')}</span>

              <div style={propRowStyle}>
                <span style={propLabelStyle}>{tr('Morph on Switch', '切换素材自动变形')}</span>
                <Switch
                  checked={morphOnSwitch}
                  onChange={onSetMorphOnSwitch}
                  ariaLabel={tr('Morph on Switch', '切换素材自动变形')}
                />
              </div>

              <SegmentedControl<number>
                fullWidth
                size="sm"
                disabled={!morphOnSwitch}
                ariaLabel={tr('Morph style', '变形风格')}
                value={morphStyle}
                onChange={onSetMorphStyle}
                options={[
                  { value: 0, label: tr('Flow', '流散') },
                  { value: 1, label: tr('Vortex', '旋涡') },
                  { value: 2, label: tr('Reform', '重构') },
                ]}
              />

              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('Morph Duration', '变形时长')}</span>
                  <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                    {durationMs} ms
                  </span>
                </div>
                <Slider
                  min={150}
                  max={1200}
                  step={10}
                  disabled={!morphOnSwitch}
                  value={durationMs}
                  onChange={onSetDurationMs}
                  ariaLabel={tr('Morph Duration', '变形时长')}
                />
              </div>

              <button
                type="button"
                className="vx-btn"
                onClick={onMorphNext}
                style={{ width: '100%', padding: '6px 10px', fontSize: 11 }}
              >
                <IconShuffle size={12} color={COLORS.accent} />
                <span>{tr('Morph to Next Asset', '变形切换至下一个素材')}</span>
              </button>
            </section>

            {/* Card 4: Agent Interaction — collapsible, collapsed by default */}
            <section id="voxlet-pixel-agent-section" className="vx-card" style={{ gap: agentOpen ? 10 : 0 }}>
              <button
                type="button"
                aria-expanded={agentOpen}
                onClick={() => setAgentOpen((open) => !open)}
                style={{
                  width: '100%',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  background: 'transparent',
                  border: 'none',
                  padding: 0,
                  cursor: 'pointer',
                  textAlign: 'left',
                }}
              >
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                  <IconBot size={13} color={COLORS.textSecondary} />
                  <span style={cardTitleStyle}>{tr('Agent Interaction', '智能体交互')}</span>
                </span>
                <IconChevronDown
                  size={13}
                  color={COLORS.textTertiary}
                  style={{
                    transform: agentOpen ? 'rotate(0deg)' : 'rotate(-90deg)',
                    transition: 'transform 160ms cubic-bezier(0.22, 1, 0.36, 1)',
                  }}
                />
              </button>

              {agentOpen && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  {/* 7 Agent States */}
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                    <span style={{ fontSize: 10.5, color: COLORS.textTertiary }}>
                      {tr('Agent State', '智能体状态')}
                    </span>
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                      {AGENT_STATE_OPTIONS.map((opt) => (
                        <button
                          key={opt.id}
                          type="button"
                          className="vx-pill"
                          data-active={agentState === opt.id ? 'true' : 'false'}
                          onClick={() => onSetAgentState(opt.id)}
                          style={{ padding: '4px 8px', fontSize: 10.5 }}
                        >
                          {lang === 'zh' ? opt.labelZh : opt.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div style={{ display: 'flex', gap: 6 }}>
                    <button type="button" className="vx-pill" onClick={() => onPoke(-2, false)}>{tr('Nudge left', '向左轻推')}</button>
                    <button type="button" className="vx-pill" onClick={() => onPoke(0, true)}>{tr('Bounce', '弹起')}</button>
                    <button type="button" className="vx-pill" onClick={() => onPoke(2, false)}>{tr('Nudge right', '向右轻推')}</button>
                  </div>
                  <details>
                    <summary style={{ cursor: 'pointer' }}>{tr('Actor parameter', '角色参数')}</summary>
                    <small>{tr('Stored on the selected actor. Effects depend on the scene.', '参数写入当前角色，效果取决于场景。')}</small>
                    <form style={{ display: 'flex', gap: 6, marginTop: 6 }} onSubmit={event => {
                      event.preventDefault();
                      const data = new FormData(event.currentTarget);
                      const name = String(data.get('name')).trim();
                      const value = Number(data.get('value'));
                      if (name && Number.isFinite(value)) onSetAgentParam(name, value);
                    }}>
                      <input className="vx-input" style={{ minWidth: 0, flex: 1 }} name="name" required
                        aria-label={tr('Parameter', '参数名')} defaultValue="focus" />
                      <input className="vx-input" style={{ width: 65 }} name="value" type="number" step="any" required
                        aria-label={tr('Value', '参数值')} defaultValue="1" />
                      <button className="vx-btn" type="submit">{tr('Set', '设置')}</button>
                    </form>
                  </details>

                  {/* 5 Emotion Chips (SVG + text, zero emojis) */}
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                    <span style={{ fontSize: 10.5, color: COLORS.textTertiary }}>
                      {tr('Emotion Burst', '情绪粒子爆发')}
                    </span>
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                      {EMOTION_BURST_OPTIONS.map(({ id, label, labelZh, Icon }) => {
                        const active = lastEmotion === id;
                        return (
                          <button
                            key={id}
                            type="button"
                            className="vx-pill"
                            data-active={active ? 'true' : 'false'}
                            onClick={() => onTriggerEmotion(id)}
                            style={{ padding: '4px 7px', fontSize: 10.5 }}
                          >
                            <Icon size={12} />
                            <span>{lang === 'zh' ? labelZh : label}</span>
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  {/* Speech Bubble Input */}
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                    <span style={{ fontSize: 10.5, color: COLORS.textTertiary }}>
                      {tr('Speech Bubble', '对话气泡')}
                    </span>
                    <form
                      onSubmit={(e) => {
                        e.preventDefault();
                        const trimmed = bubbleDraft.trim();
                        if (!trimmed) return;
                        onSendSpeechBubble(trimmed);
                        setBubbleDraft('');
                      }}
                      style={{ display: 'flex', gap: 6 }}
                    >
                      <input
                        type="text"
                        className="vx-input"
                        placeholder={tr('Type speech bubble...', '输入对话气泡内容...')}
                        value={bubbleDraft}
                        onChange={(e) => setBubbleDraft(e.target.value)}
                        style={{ flex: 1, minWidth: 0, fontSize: 11 }}
                      />
                      <button
                        type="submit"
                        className="vx-btn vx-btn-primary"
                        style={{ padding: '5px 10px', fontSize: 11 }}
                      >
                        {tr('Send', '发送')}
                      </button>
                    </form>
                  </div>

                  {/* Lip-Sync Slider */}
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                    <div style={propRowStyle}>
                      <span style={propLabelStyle}>{tr('Lip-Sync Audio', '语音口型音量')}</span>
                      <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                        {Math.round(audioLevel * 100)}%
                      </span>
                    </div>
                    <Slider
                      min={0}
                      max={1}
                      step={0.02}
                      value={audioLevel}
                      onChange={onSetAudioLevel}
                      ariaLabel={tr('Lip-Sync Audio', '语音口型音量')}
                    />
                  </div>

                  {/* Secondary Motion (FFD) Opt-in Switch */}
                  <div
                    style={propRowStyle}
                    title={tr(
                      'Opt-in procedural FFD breathing and sway deformation (off by default to preserve crisp sprites).',
                      '可选程序化 FFD 呼吸微晃（默认关闭，保持精灵原始形态不形变）。'
                    )}
                  >
                    <span style={propLabelStyle}>{tr('Secondary Motion (FFD)', '次级微动 (FFD)')}</span>
                    <Switch
                      checked={secondaryMotionEnabled}
                      onChange={onSetSecondaryMotionEnabled}
                      ariaLabel={tr('Secondary Motion (FFD)', '次级微动 (FFD)')}
                    />
                  </div>

                  {/* State Machine Preset */}
                  <div
                    style={{
                      borderTop: BORDER,
                      paddingTop: 9,
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 7,
                    }}
                  >
                    <div style={propRowStyle}>
                      <span style={{ fontSize: 11, color: COLORS.textSecondary }}>
                        {tr('State Machine', '状态机预设')}
                      </span>
                      <span
                        style={{
                          fontSize: 10,
                          color: stateMachineActive ? COLORS.green : COLORS.textTertiary,
                        }}
                      >
                        {stateMachineActive ? tr('Active', '已启用') : tr('Default', '默认')}
                      </span>
                    </div>
                    <SegmentedControl<AgentStateMachinePresetId>
                      fullWidth
                      size="xs"
                      ariaLabel={tr('State Machine preset', '状态机风格预设')}
                      value={stateMachinePreset}
                      onChange={onSelectStateMachinePreset}
                      options={STATE_MACHINE_PRESETS.map((p) => ({
                        value: p.value,
                        label: lang === 'zh' ? p.labelZh : p.label,
                      }))}
                    />
                    <button
                      type="button"
                      className={stateMachineActive ? 'vx-btn' : 'vx-btn vx-btn-primary'}
                      onClick={() => onApplyStateMachine(stateMachinePreset, !stateMachineActive)}
                      style={{
                        width: '100%',
                        padding: '6px 10px',
                        fontSize: 11,
                        borderColor: stateMachineActive ? 'rgba(48, 209, 88, 0.4)' : undefined,
                        color: stateMachineActive ? COLORS.green : undefined,
                      }}
                    >
                      {stateMachineActive ? (
                        <>
                          <IconCheck size={12} />
                          <span>{tr('Active · Click to Disable', '已生效 · 点击关闭')}</span>
                        </>
                      ) : (
                        <span>{tr('Apply State Machine', '应用状态机')}</span>
                      )}
                    </button>
                  </div>
                </div>
              )}
            </section>
          </>
        )}

        {activeTab === 'stage' && (
          <>
            {/* Card 1: Lighting & Quality */}
            <section className="vx-card">
              <span style={cardTitleStyle}>{tr('Lighting & Quality', '光照与画质')}</span>

              <SegmentedControl<'day' | 'night'>
                fullWidth
                size="sm"
                ariaLabel={tr('Day or Night lighting', '日间或夜间光照')}
                value={nightBlend >= 0.5 ? 'night' : 'day'}
                onChange={(mode) => onSetNightBlend(mode === 'night' ? 1 : 0)}
                options={[
                  { value: 'day', label: tr('Day', '日间'), icon: <IconSun size={12} /> },
                  { value: 'night', label: tr('Night', '夜间'), icon: <IconMoon size={12} /> },
                ]}
              />

              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('Night Blend', '夜间混合')}</span>
                  <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                    {Math.round(nightBlend * 100)}%
                  </span>
                </div>
                <Slider
                  min={0}
                  max={1}
                  step={0.02}
                  value={nightBlend}
                  onChange={onSetNightBlend}
                  ariaLabel={tr('Night Blend', '夜间混合')}
                />
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('Pixel Grid', '像素网格倍率')}</span>
                  <span className="vx-num" style={{ fontSize: 10.5, color: COLORS.textTertiary }}>
                    {pixelUpscaleOverridden
                      ? `${pixelUpscale}×`
                      : `${tr('Auto', '自动')} (${pixelUpscale}×)`}
                  </span>
                </div>
                <SegmentedControl<'auto' | 1 | 2 | 4>
                  fullWidth
                  size="xs"
                  ariaLabel={tr('Pixel Grid scale', '像素网格倍率')}
                  value={pixelGridValue}
                  onChange={(v) => onSetPixelUpscale(v === 'auto' ? null : v)}
                  options={[
                    { value: 'auto', label: tr('Auto', '自动') },
                    { value: 1, label: '1×' },
                    { value: 2, label: '2×' },
                    { value: 4, label: '4×' },
                  ]}
                />
              </div>

              <div style={propRowStyle}>
                <span style={propLabelStyle}>{tr('Transparent BG', '透明背景')}</span>
                <Switch
                  checked={transparentBg}
                  onChange={onSetTransparentBg}
                  ariaLabel={tr('Transparent BG', '透明背景')}
                />
              </div>
            </section>

            {/* Card 2: HD-2D Renderer */}
            <section className="vx-card">
              <span style={cardTitleStyle}>{tr('HD-2D Renderer', 'HD-2D 渲染参数')}</span>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('Sprite Lighting', '精灵打光')}</span>
                  <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                    {Math.round(spriteLighting * 100)}%
                  </span>
                </div>
                <Slider
                  min={0}
                  max={1}
                  step={0.02}
                  value={spriteLighting}
                  onChange={onSetSpriteLighting}
                  ariaLabel={tr('Sprite Lighting', '精灵打光')}
                />
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('Parallax', '分层视差')}</span>
                  <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                    {Math.round(parallaxStrength * 100)}%
                  </span>
                </div>
                <Slider
                  min={0}
                  max={1}
                  step={0.02}
                  value={parallaxStrength}
                  onChange={onSetParallaxStrength}
                  ariaLabel={tr('Parallax', '分层视差')}
                />
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('Depth of Field', '景深虚化')}</span>
                  <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                    {Math.round(dofStrength * 100)}%
                  </span>
                </div>
                <Slider
                  min={0}
                  max={1}
                  step={0.02}
                  value={dofStrength}
                  onChange={onSetDofStrength}
                  ariaLabel={tr('Depth of Field', '景深虚化')}
                />
              </div>
            </section>

            {/* Card 2b: Hollow 3D Surfel Shell (visible when Surfel scene is active) */}
            {surfelPoints > 0 && (
              <section className="vx-card">
                <div style={propRowStyle}>
                  <span style={cardTitleStyle}>{tr('3D Surfel Shell', '3D 空壳表层粒子')}</span>
                  <span className="vx-num" style={{ fontSize: 10.5, color: '#82c4ff' }}>
                    {surfelPoints.toLocaleString()} pts · {(surfelVramBytes / 1024).toFixed(0)} KB
                  </span>
                </div>

                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('1px Silhouette Outline', '1px 外轮廓描边')}</span>
                  <Switch
                    checked={surfelOutline}
                    onChange={(v) => onSetSurfelOutline?.(v)}
                    ariaLabel={tr('1px Silhouette Outline', '1px 外轮廓描边')}
                  />
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div style={propRowStyle}>
                    <span style={propLabelStyle}>{tr('Progressive LOD Bias', '渐进式 LOD 密度')}</span>
                    <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                      {Math.round(surfelLodBias * 100)}%
                    </span>
                  </div>
                  <Slider
                    min={0.25}
                    max={2.0}
                    step={0.05}
                    value={surfelLodBias}
                    onChange={(v) => onSetSurfelLodBias?.(v)}
                    ariaLabel={tr('Progressive LOD Bias', '渐进式 LOD 密度')}
                  />
                </div>

                <div style={propRowStyle}>
                  <span style={propLabelStyle}>{tr('GPU Compute Skinning', 'GPU Compute 预变换')}</span>
                  <Switch
                    checked={surfelComputeSkin}
                    onChange={(v) => onSetSurfelComputeSkin?.(v)}
                    ariaLabel={tr('GPU Compute Skinning', 'GPU Compute 预变换')}
                  />
                </div>
              </section>
            )}

            {/* Card 3: Camera Presets */}
            <section className="vx-card">
              <span style={cardTitleStyle}>{tr('Camera Presets', '机位预设')}</span>
              {selectedAsset.cameraPresets && selectedAsset.cameraPresets.length > 0 ? (
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6 }}>
                  {selectedAsset.cameraPresets.map((preset) => (
                    <button
                      key={preset.id}
                      type="button"
                      className="vx-pill"
                      data-active={activePresetId === preset.id ? 'true' : 'false'}
                      onClick={() => onSelectPreset(preset.id)}
                      style={{ padding: '6px 8px' }}
                    >
                      {localizePresetLabel(preset.id, preset.label, lang)}
                    </button>
                  ))}
                </div>
              ) : (
                <div style={{ fontSize: 11, color: COLORS.textTertiary, lineHeight: 1.5 }}>
                  {tr(
                    'Orthographic 2D/2.5D framing active. Drag canvas to pan or scroll to zoom into pixel detail.',
                    '当前为正交 2D/2.5D 取景，拖拽画布可平移，滚轮可放大查看像素细节。'
                  )}
                </div>
              )}
            </section>

            {/* Card 4: Viewport Controls */}
            <section className="vx-card">
              <span style={cardTitleStyle}>{tr('Viewport Controls', '视口控制')}</span>
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: selectedAsset.category === '3d-voxel' ? '1fr 1fr' : '1fr',
                  gap: 6,
                }}
              >
                <button
                  type="button"
                  className="vx-btn"
                  onClick={onToggleDragMode}
                  style={{
                    borderColor: dragMode === 'orbit' ? COLORS.accentBorder : undefined,
                    background: dragMode === 'orbit' ? COLORS.accentSoft : undefined,
                    color: dragMode === 'orbit' ? '#82c4ff' : undefined,
                  }}
                >
                  {dragMode === 'orbit' ? <IconOrbit size={13} /> : <IconHand size={13} />}
                  <span>
                    {tr('Drag', '拖拽')}: {dragMode === 'orbit' ? tr('Orbit', '旋转') : tr('Pan', '平移')}
                  </span>
                </button>
                {selectedAsset.category === '3d-voxel' && (
                  <button
                    type="button"
                    className="vx-btn"
                    onClick={onToggleTour}
                    style={{
                      borderColor: tourPlaying ? 'rgba(255, 159, 10, 0.5)' : undefined,
                      background: tourPlaying ? 'rgba(255, 159, 10, 0.14)' : undefined,
                      color: tourPlaying ? COLORS.amber : undefined,
                    }}
                  >
                    {tourPlaying ? <IconStop size={12} /> : <IconPlay size={12} />}
                    <span>{tourPlaying ? tr('Stop Tour', '停止巡航') : tr('Auto Tour', '自动巡航')}</span>
                  </button>
                )}
              </div>

              <button
                type="button"
                className="vx-btn"
                onClick={onResetCam}
                style={{ width: '100%' }}
              >
                <IconReset size={13} color={COLORS.textSecondary} />
                <span>{tr('Reset Camera (R)', '重置镜头 (R)')}</span>
              </button>

              <div
                className="vx-num"
                style={{
                  fontSize: 10,
                  color: COLORS.textTertiary,
                  textAlign: 'center',
                }}
              >
                {tr('WASD Pan · Q/E Orbit · R Reset · C Clips', 'WASD 平移 · Q/E 旋转 · R 重置 · C 切换动作')}
              </div>
            </section>
          </>
        )}

        {activeTab === 'curves' && (
          <section className="vx-card">
            <span style={cardTitleStyle}>{tr('Transition Easing', '过渡缓动曲线')}</span>
            <CurveEditor
              compact
              value={curve}
              onChange={onCurveChange}
              playheadT={playheadT}
              onReplayMorph={onReplayMorph}
            />
            <div
              style={{
                borderTop: BORDER,
                paddingTop: 9,
                display: 'flex',
                flexDirection: 'column',
                gap: 4,
              }}
            >
              <div style={propRowStyle}>
                <span style={propLabelStyle}>{tr('Arc Lift', '弧线抬升')}</span>
                <span className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary }}>
                  {arcStrength.toFixed(2)}
                </span>
              </div>
              <Slider
                min={0}
                max={1}
                step={0.02}
                value={arcStrength}
                onChange={onSetArcStrength}
                ariaLabel={tr('Arc Lift', '弧线抬升')}
              />
            </div>
          </section>
        )}
      </div>
    </aside>
  );
};
