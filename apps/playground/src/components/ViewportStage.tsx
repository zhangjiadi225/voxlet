import React, { useState } from 'react';
import { VoxletCanvas, type VoxletCanvasHandle } from '@voxlet/web';
import type {
  ActorRigSpec,
  EvaluatedFrame,
  MotionClip,
  RenderMode,
  RenderStyleOptions,
  ThemeMode,
  ViewCamera,
} from '@voxlet/core';
import { Box, Grid, Pause, Play, RotateCcw, SunMoon, Upload } from 'lucide-react';

interface ViewportStageProps {
  canvasRef: React.RefObject<VoxletCanvasHandle | null>;
  rig: ActorRigSpec;
  camera: ViewCamera;
  renderStyle: RenderStyleOptions;
  theme: ThemeMode;
  renderMode: RenderMode;
  reduceMotion: boolean;
  paused: boolean;
  scrubTimeMs: number | null;
  speedScale: number;
  ampScale: number;
  overrideClip: MotionClip | null;
  frameSample: EvaluatedFrame | null;
  fps: number;
  totalVoxels: number;
  onFrameSample: (frame: EvaluatedFrame, fps: number) => void;
  onToggleRenderMode: () => void;
  onToggleTheme: () => void;
  onTogglePause: () => void;
  onSpeedChange: (speed: number) => void;
  onOpenImportStrip: () => void;
}

export const ViewportStage: React.FC<ViewportStageProps> = ({
  canvasRef,
  rig,
  camera,
  renderStyle,
  theme,
  renderMode,
  reduceMotion,
  paused,
  scrubTimeMs,
  speedScale,
  ampScale,
  overrideClip,
  frameSample,
  fps,
  totalVoxels,
  onFrameSample,
  onToggleRenderMode,
  onToggleTheme,
  onTogglePause,
  onSpeedChange,
  onOpenImportStrip,
}) => {
  const [stageSize, setStageSize] = useState(280);
  const [explode, setExplode] = useState(0);
  const [showGuides, setShowGuides] = useState(true);
  const [autoTurntable, setAutoTurntable] = useState(false);

  const yawDeg = frameSample
    ? Math.round((((frameSample.pose.yaw + (camera.yaw ?? 0)) * 180) / Math.PI))
    : 19;

  return (
    <main className={`viewport-root ${theme === 'light' ? 'light-stage' : ''}`}>
      <div className="viewport-toolbar">
        <div className="topbar-left">
          <button
            type="button"
            className={`chip-btn ${renderMode === 'stack' ? 'active' : ''}`}
            onClick={onToggleRenderMode}
          >
            <Box size={12} />
            <span>{renderMode === 'stack' ? '2.5D' : '2D'}</span>
          </button>
          <button
            type="button"
            className={`chip-btn ${showGuides ? 'active' : ''}`}
            onClick={() => setShowGuides((v) => !v)}
          >
            <Grid size={12} />
            <span>网格</span>
          </button>
          <button
            type="button"
            className={`chip-btn ${autoTurntable ? 'active' : ''}`}
            onClick={() => setAutoTurntable((v) => !v)}
          >
            <span>转盘</span>
          </button>
          <button
            type="button"
            className="chip-btn"
            onClick={() => canvasRef.current?.resetTurntable()}
          >
            <RotateCcw size={12} />
            <span>归位</span>
          </button>
        </div>

        <div className="topbar-center">
          <button type="button" className="chip-btn" onClick={onTogglePause}>
            {paused ? <Play size={12} /> : <Pause size={12} />}
            <span>{paused ? '播放' : '暂停'}</span>
          </button>
          {[0.25, 0.5, 1, 2].map((spd) => (
            <button
              key={spd}
              type="button"
              className={`chip-btn ${speedScale === spd ? 'active' : ''}`}
              onClick={() => onSpeedChange(spd)}
            >
              {spd}x
            </button>
          ))}
        </div>

        <div className="topbar-right">
          <label
            style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 11, color: '#9b9ba6' }}
          >
            <span>层展</span>
            <input
              type="range"
              min="0"
              max="1"
              step="0.02"
              value={explode}
              onChange={(e) => setExplode(Number(e.target.value))}
              style={{ width: 62, accentColor: '#f59e0b' }}
            />
          </label>
          <button type="button" className="chip-btn" onClick={onToggleTheme}>
            <SunMoon size={12} />
            <span>{theme === 'dark' ? '深色' : '浅色'}</span>
          </button>
        </div>
      </div>

      <div
        className="viewport-canvas-area"
        onWheel={(e) => {
          setStageSize((s) => Math.max(110, Math.min(400, s - Math.sign(e.deltaY) * 14)));
        }}
      >
        <div className="viewport-telemetry mono">
          <div>
            CLIP: <span style={{ color: '#38bdf8' }}>{frameSample?.clipId ?? 'rest'}</span> ·
            PARTS: {rig.parts?.length ?? 0} · VOXELS: {totalVoxels}
          </div>
          <div>
            FPS: {fps} · YAW: {yawDeg}° · PITCH: {(camera.pitchScale ?? 0.68).toFixed(2)} · ZOOM:{' '}
            {(camera.zoom ?? 1).toFixed(2)}x
          </div>
          <div>DRAG: 360° 拖拽 · 滚轮视口缩放 ({stageSize}px)</div>
        </div>

        <VoxletCanvas
          ref={canvasRef}
          size={stageSize}
          rig={rig}
          camera={camera}
          renderStyle={renderStyle}
          theme={theme}
          renderMode={renderMode}
          reduceMotion={reduceMotion}
          interactiveTurntable
          autoTurntable={autoTurntable}
          paused={paused}
          scrubTimeMs={scrubTimeMs}
          explode={explode}
          speedScale={speedScale}
          ampScale={ampScale}
          showGuides={showGuides}
          overrideClip={overrideClip}
          onFrameSample={onFrameSample}
        />

        {totalVoxels === 0 && (
          <div className="blank-stage-hint">
            <div style={{ fontWeight: 600, fontSize: 13 }}>空白画布 · 自由创作</div>
            <div style={{ fontSize: 11, color: '#a1a1aa' }}>
              在左侧 Z 切片画板涂色，或导入一张 PNG 叠片条带
            </div>
            <button type="button" className="chip-btn active" onClick={onOpenImportStrip}>
              <Upload size={12} />
              <span>导入 PNG 叠片条带</span>
            </button>
          </div>
        )}
      </div>
    </main>
  );
};
