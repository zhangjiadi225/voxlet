import React, { useState } from 'react';
import { VoxletCanvas, type VoxletCanvasHandle } from '@voxlet/web';
import type {
  CharacterSpec,
  EvaluatedFrame,
  MotionClip,
  PaletteSlots,
  RenderMode,
  ThemeMode,
} from '@voxlet/core';
import { Box, Grid, Pause, Play, RotateCcw, SunMoon } from 'lucide-react';

interface ViewportStageProps {
  canvasRef: React.RefObject<VoxletCanvasHandle | null>;
  character: CharacterSpec;
  lightPalette: PaletteSlots;
  darkPalette: PaletteSlots;
  theme: ThemeMode;
  stateId: string;
  renderMode: RenderMode;
  reduceMotion: boolean;
  paused: boolean;
  scrubTimeMs: number | null;
  speedScale: number;
  ampScale: number;
  overrideClip: MotionClip | null;
  layerMute: Partial<Record<'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5', boolean>>;
  frameSample: EvaluatedFrame | null;
  fps: number;
  onFrameSample: (frame: EvaluatedFrame, fps: number) => void;
  onToggleRenderMode: () => void;
  onToggleTheme: () => void;
  onTogglePause: () => void;
  onSpeedChange: (speed: number) => void;
}

export const ViewportStage: React.FC<ViewportStageProps> = ({
  canvasRef,
  character,
  lightPalette,
  darkPalette,
  theme,
  stateId,
  renderMode,
  reduceMotion,
  paused,
  scrubTimeMs,
  speedScale,
  ampScale,
  overrideClip,
  layerMute,
  frameSample,
  fps,
  onFrameSample,
  onToggleRenderMode,
  onToggleTheme,
  onTogglePause,
  onSpeedChange,
}) => {
  const [zoom, setZoom] = useState(196);
  const [explode, setExplode] = useState(0);
  const [showGuides, setShowGuides] = useState(true);
  const [autoTurntable, setAutoTurntable] = useState(false);

  const activePalette = theme === 'dark' ? darkPalette : lightPalette;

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
            <span>{paused ? '继续' : '暂停'}</span>
          </button>
          {[0.25, 0.5, 1, 1.5].map((sp) => (
            <button
              key={sp}
              type="button"
              className={`chip-btn mono ${speedScale === sp ? 'active' : ''}`}
              onClick={() => onSpeedChange(sp)}
            >
              {sp}x
            </button>
          ))}
        </div>

        <div className="topbar-right">
          <span style={{ fontSize: 11, color: '#9b9ba6', whiteSpace: 'nowrap' }}>层展</span>
          <input
            type="range"
            min={0}
            max={100}
            value={Math.round(explode * 100)}
            onChange={(e) => setExplode(Number(e.target.value) / 100)}
            style={{ width: 64, accentColor: '#f59e0b' }}
          />
          <button type="button" className="chip-btn" onClick={onToggleTheme}>
            <SunMoon size={12} />
            <span>{theme === 'dark' ? '深色' : '浅色'}</span>
          </button>
        </div>
      </div>

      <div
        className="viewport-canvas-area"
        onWheel={(e) => {
          setZoom((z) => Math.max(96, Math.min(280, z - e.deltaY * 0.15)));
        }}
      >
        <div className="viewport-telemetry mono">
          <div>
            CLIP: <strong style={{ color: '#f59e0b' }}>{frameSample?.clipId ?? stateId}</strong>{' '}
            {frameSample?.isCommandActive ? '(CMD)' : '(STATE)'}{' '}
            {frameSample?.isBlending ? '· BLEND' : ''}
          </div>
          <div>
            FPS: {fps} · YAW: {frameSample ? (frameSample.pose.yaw * (180 / Math.PI)).toFixed(0) : 0}° · DY:{' '}
            {frameSample ? frameSample.pose.dy.toFixed(2) : '0.00'}
          </div>
          <div>
            SCALE: {frameSample ? `${frameSample.pose.scaleX.toFixed(2)}×${frameSample.pose.scaleY.toFixed(2)}` : '1.00×1.00'} ·
            DRAG: 360° 拖拽 / 滚轮缩放 ({zoom}px)
          </div>
        </div>

        <VoxletCanvas
          ref={canvasRef}
          size={zoom}
          character={character}
          palette={activePalette}
          theme={theme}
          stateId={stateId}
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
          layerMute={layerMute}
          onFrameSample={onFrameSample}
        />

        <div className="multi-size-dock">
          <div className="size-strip">
            <div className="size-sample light-pill">
              <VoxletCanvas
                size={24}
                character={character}
                palette={lightPalette}
                theme="light"
                stateId={stateId}
                renderMode={renderMode}
                reduceMotion={reduceMotion}
                paused={paused}
                scrubTimeMs={scrubTimeMs}
                speedScale={speedScale}
                ampScale={ampScale}
                overrideClip={overrideClip}
              />
              <span className="mono" style={{ fontSize: 11 }}>
                24pt 顶栏/浅底
              </span>
            </div>

            <div className="size-sample dark-pill">
              <VoxletCanvas
                size={24}
                character={character}
                palette={darkPalette}
                theme="dark"
                stateId={stateId}
                renderMode={renderMode}
                reduceMotion={reduceMotion}
                paused={paused}
                scrubTimeMs={scrubTimeMs}
                speedScale={speedScale}
                ampScale={ampScale}
                overrideClip={overrideClip}
              />
              <span className="mono" style={{ fontSize: 11 }}>
                24pt 深底
              </span>
            </div>

            <div className="size-sample dark-pill">
              <VoxletCanvas
                size={28}
                character={character}
                palette={darkPalette}
                theme="dark"
                stateId={stateId}
                renderMode={renderMode}
                reduceMotion={reduceMotion}
                paused={paused}
                scrubTimeMs={scrubTimeMs}
                speedScale={speedScale}
                ampScale={ampScale}
                overrideClip={overrideClip}
              />
              <span className="mono" style={{ fontSize: 11 }}>
                28pt 列表
              </span>
            </div>

            <div className="size-sample light-pill">
              <VoxletCanvas
                size={44}
                character={character}
                palette={lightPalette}
                theme="light"
                stateId={stateId}
                renderMode={renderMode}
                reduceMotion={reduceMotion}
                paused={paused}
                scrubTimeMs={scrubTimeMs}
                speedScale={speedScale}
                ampScale={ampScale}
                overrideClip={overrideClip}
              />
              <span className="mono" style={{ fontSize: 11 }}>
                44pt 挂件
              </span>
            </div>
          </div>
        </div>
      </div>
    </main>
  );
};
