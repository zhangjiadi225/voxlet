import React from 'react';
import {
  INSPECTOR_TABS,
  type InspectorTabId,
  type StudioAsset,
} from '../../registries';
import { BORDER, MONO, panelSectionStyle, sectionTitleStyle } from '../../shared';
import { CurveEditor, type CubicBezierCurve } from './CurveEditor';

export interface InspectorPanelProps {
  activeTab: InspectorTabId;
  onChangeTab: (tab: InspectorTabId) => void;
  selectedAsset: StudioAsset;
  nightBlend: number;
  dragMode: 'pan' | 'orbit';
  tourPlaying: boolean;
  activePresetId: string;
  subframeSmooth: boolean;
  clipMorph: boolean;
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
  onToggleDragMode: () => void;
  onToggleTour: () => void;
  onResetCam: () => void;
  onSetSubframeSmooth: (v: boolean) => void;
  onSetClipMorph: (v: boolean) => void;
  onSetDurationMs: (ms: number) => void;
  onSetArcStrength: (v: number) => void;
  onTriggerShatter: () => void;
  onTriggerImplode: () => void;
  onSetDeformAmount: (v: number) => void;
  onCurveChange: (c: CubicBezierCurve) => void;
  onReplayMorph: () => void;
  onOpenClipPicker: () => void;
}

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  activeTab,
  onChangeTab,
  selectedAsset,
  nightBlend,
  dragMode,
  tourPlaying,
  activePresetId,
  subframeSmooth,
  clipMorph,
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
  onToggleDragMode,
  onToggleTour,
  onResetCam,
  onSetSubframeSmooth,
  onSetClipMorph,
  onSetDurationMs,
  onSetArcStrength,
  onTriggerShatter,
  onTriggerImplode,
  onSetDeformAmount,
  onCurveChange,
  onReplayMorph,
  onOpenClipPicker,
}) => (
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
        overflow: 'hidden',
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
