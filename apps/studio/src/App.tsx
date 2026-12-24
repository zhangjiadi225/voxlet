import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  VoxletStage,
  type VoxletEngineEvent,
  type VoxletStageHandle,
  type WasmVoxletModule,
} from '@voxlet/web';
import { PLAYGROUND_SCENES, type PlaygroundScene } from './scenes';

type ViewMode = 'live' | 'preview';

export const App: React.FC = () => {
  const stageRef = useRef<VoxletStageHandle | null>(null);
  const [sceneId, setSceneId] = useState<PlaygroundScene['id']>('deepseek-whale-stage');
  const [viewMode, setViewMode] = useState<ViewMode>('live');
  const [fallbackReason, setFallbackReason] = useState<string | null>(null);
  const [fps, setFps] = useState(60);
  const [paused, setPaused] = useState(false);
  const [tourPlaying, setTourPlaying] = useState(false);
  const [nightBlend, setNightBlend] = useState(0);
  const [timeScale, setTimeScale] = useState(1);
  const [activeClip, setActiveClip] = useState<string>('idle');
  const [activePreset, setActivePreset] = useState<string>('rainbow_bridge_climax');
  const [bundleBytes, setBundleBytes] = useState<Uint8Array | null>(null);
  const [activeCues, setActiveCues] = useState<string[]>([]);
  const [statusText, setStatusText] = useState<string>('初始化 Playground ...');

  const scene = useMemo(
    () => PLAYGROUND_SCENES.find((s) => s.id === sceneId) ?? PLAYGROUND_SCENES[0],
    [sceneId]
  );

  // Detect WebGPU & prebuilt WASM glue up front so Playground falls back cleanly with zero blank screen.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      const hasWebGpu = typeof navigator !== 'undefined' && 'gpu' in navigator;
      if (!hasWebGpu) {
        if (!cancelled) {
          setViewMode('preview');
          setFallbackReason('当前浏览器不支持 WebGPU，已自动切换至实机 Metal GPU 渲染预览。');
        }
        return;
      }
      try {
        const res = await fetch('/wasm/voxlet_ffi.js', { method: 'HEAD' });
        if (!res.ok || (res.headers.get('content-type') ?? '').includes('text/html')) {
          if (!cancelled) {
            setViewMode('preview');
            setFallbackReason(
              '尚未构建 WebGPU WASM 胶水包（/wasm/voxlet_ffi.js），已自动展示实机 Metal GPU 渲染结果。'
            );
          }
        }
      } catch {
        if (!cancelled) {
          setViewMode('preview');
          setFallbackReason(
            '尚未检测到 /wasm/voxlet_ffi.js，已自动展示实机 Metal GPU 渲染结果。'
          );
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const handleSceneSelect = (next: PlaygroundScene) => {
    setSceneId(next.id);
    setBundleBytes(null);
    setTourPlaying(false);
    setActiveCues([]);
    if (next.clips?.length) {
      setActiveClip(next.clips[0].id);
    }
    if (next.presets?.length) {
      setActivePreset(next.presets[0].id);
    }
  };

  const handleEvents = (events: VoxletEngineEvent[]) => {
    for (const ev of events) {
      if (ev.event === 'ready') {
        setStatusText(
          `${ev.bundle_id} | Chunks: ${ev.chunks} | Bricks: ${ev.bricks} | Actors: ${ev.actors}`
        );
      } else if (ev.event === 'directorCueChanged') {
        setActiveCues((prev) =>
          ev.active
            ? Array.from(new Set([...prev, ev.cue_id]))
            : prev.filter((id) => id !== ev.cue_id)
        );
      }
    }
  };

  const previewMedia = useMemo(() => {
    if (scene.clips?.length) {
      if (nightBlend >= 0.5 && scene.nightImage) {
        return { src: scene.nightImage, caption: `${scene.label} · 夜景蓝光实机渲染` };
      }
      const clip = scene.clips.find((c) => c.id === activeClip) ?? scene.clips[0];
      return {
        src: paused ? scene.dayImage : clip.previewGif,
        caption: `${scene.label} · ${clip.label}（${clip.id}）`,
      };
    }
    if (tourPlaying && scene.tourGif) {
      return { src: scene.tourGif, caption: `${scene.label} · 自动展卷动图` };
    }
    if (nightBlend >= 0.5 && scene.nightImage) {
      return { src: scene.nightImage, caption: `${scene.label} · 夜景实机渲染` };
    }
    return { src: scene.dayImage, caption: `${scene.label} · 白昼实机渲染` };
  }, [scene, activeClip, nightBlend, paused, tourPlaying]);

  return (
    <div
      style={{
        display: 'grid',
        gridTemplateRows: '56px 1fr 68px',
        height: '100vh',
        width: '100vw',
        background: '#0f131d',
        color: '#f4f1ea',
      }}
    >
      {/* Top Bar: Brand + Scene Switcher + Mode Toggle + Upload */}
      <header
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '0 16px',
          background: '#161b27',
          borderBottom: '1px solid #263044',
          gap: 12,
          overflowX: 'auto',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 12, flexShrink: 0 }}>
          <strong style={{ color: '#e6c88c', letterSpacing: 0.6 }}>VOXLET PLAYGROUND</strong>
          <div style={{ display: 'flex', gap: 6 }}>
            {PLAYGROUND_SCENES.map((item) => {
              const selected = item.id === scene.id;
              return (
                <button
                  key={item.id}
                  onClick={() => handleSceneSelect(item)}
                  style={{
                    background: selected ? '#3b5bb5' : '#222b3e',
                    color: '#fff',
                    border: `1px solid ${selected ? '#6b8cff' : '#33415c'}`,
                    borderRadius: 6,
                    padding: '5px 11px',
                    fontSize: 12,
                    cursor: 'pointer',
                  }}
                >
                  {item.label}
                </button>
              );
            })}
          </div>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12, flexShrink: 0 }}>
          <div
            style={{
              display: 'inline-flex',
              border: '1px solid #33415c',
              borderRadius: 6,
              overflow: 'hidden',
            }}
          >
            <button
              onClick={() => {
                setFallbackReason(null);
                setViewMode('live');
              }}
              style={{
                background: viewMode === 'live' ? '#2c4c8c' : '#1b2333',
                color: '#fff',
                border: 'none',
                padding: '5px 10px',
                fontSize: 12,
                cursor: 'pointer',
              }}
            >
              WebGPU 实时
            </button>
            <button
              onClick={() => setViewMode('preview')}
              style={{
                background: viewMode === 'preview' ? '#2c4c8c' : '#1b2333',
                color: '#fff',
                border: 'none',
                padding: '5px 10px',
                fontSize: 12,
                cursor: 'pointer',
              }}
            >
              实机渲染预览
            </button>
          </div>

          <label
            style={{
              background: '#26334c',
              border: '1px solid #3a4c6f',
              padding: '5px 10px',
              borderRadius: 6,
              cursor: 'pointer',
            }}
          >
            导入 .vxc
            <input
              type="file"
              accept=".vxc"
              style={{ display: 'none' }}
              onChange={async (e) => {
                const file = e.target.files?.[0];
                if (!file) return;
                const buf = new Uint8Array(await file.arrayBuffer());
                setBundleBytes(buf);
                setViewMode('live');
                setFallbackReason(null);
              }}
            />
          </label>

          {viewMode === 'live' && (
            <span style={{ color: '#7dd3fc', fontVariantNumeric: 'tabular-nums', minWidth: 54 }}>
              {fps} FPS
            </span>
          )}
        </div>
      </header>

      {/* Main Viewport */}
      <main
        style={{
          position: 'relative',
          overflow: 'hidden',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          background: nightBlend >= 0.5 ? '#101624' : '#e6edf6',
          transition: 'background 0.25s ease',
        }}
      >
        {viewMode === 'live' ? (
          <VoxletStage
            ref={stageRef}
            wasmModuleLoader={() => {
              const wasmEntryUrl = '/wasm/voxlet_ffi.js';
              return import(/* @vite-ignore */ wasmEntryUrl) as Promise<WasmVoxletModule>;
            }}
            bundleUrl={scene.bundleUrl}
            bundleBytes={bundleBytes}
            pixelUpscale={scene.upscale}
            paused={paused}
            onEvents={handleEvents}
            onFpsSample={setFps}
            onError={(msg) => {
              setStatusText(`WebGPU 不可用: ${msg}`);
              setFallbackReason(`WebGPU 实时加载失败（${msg}），已自动切换至实机渲染预览。`);
              setViewMode('preview');
            }}
          />
        ) : (
          <div
            style={{
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'center',
              gap: 14,
              padding: 24,
              maxWidth: '100%',
              maxHeight: '100%',
            }}
          >
            <img
              src={previewMedia.src}
              alt={previewMedia.caption}
              style={{
                maxHeight: 'calc(100vh - 230px)',
                maxWidth: 'min(92vw, 980px)',
                objectFit: 'contain',
                borderRadius: 10,
                boxShadow: '0 18px 42px rgba(0, 0, 0, 0.35)',
                imageRendering: scene.upscale === 1 ? 'pixelated' : 'auto',
              }}
            />
            <div
              style={{
                textAlign: 'center',
                color: nightBlend >= 0.5 ? '#d6deee' : '#24324a',
                fontSize: 13,
              }}
            >
              <strong>{previewMedia.caption}</strong> · {scene.subtitle}
              <div style={{ fontSize: 11, opacity: 0.78, marginTop: 4 }}>{scene.statsSummary}</div>
              {scene.notice && (
                <div style={{ fontSize: 11, opacity: 0.7, marginTop: 4 }}>{scene.notice}</div>
              )}
            </div>
          </div>
        )}

        {/* Non-intrusive Status / Fallback Banner */}
        {(fallbackReason || activeCues.length > 0 || viewMode === 'live') && (
          <div
            style={{
              position: 'absolute',
              top: 12,
              left: 12,
              display: 'flex',
              flexDirection: 'column',
              gap: 6,
              maxWidth: 520,
              pointerEvents: 'none',
            }}
          >
            {viewMode === 'live' && (
              <div
                style={{
                  fontSize: 11,
                  padding: '4px 10px',
                  borderRadius: 6,
                  background: 'rgba(15, 19, 29, 0.72)',
                  color: '#cbd5e1',
                }}
              >
                {statusText}
              </div>
            )}
            {fallbackReason && viewMode === 'preview' && (
              <div
                style={{
                  fontSize: 11,
                  padding: '6px 10px',
                  borderRadius: 6,
                  background: 'rgba(15, 19, 29, 0.82)',
                  color: '#e2e8f0',
                  border: '1px solid rgba(125, 211, 252, 0.35)',
                }}
              >
                {fallbackReason}{' '}
                <code style={{ color: '#7dd3fc' }}>pnpm run playground</code> 可编译全部 .vxc 并启用实时交互。
              </div>
            )}
            {activeCues.length > 0 && (
              <div
                style={{
                  fontSize: 11,
                  padding: '4px 10px',
                  borderRadius: 99,
                  background: '#5e2320',
                  color: '#ffd2a6',
                  width: 'fit-content',
                }}
              >
                剧情触发: {activeCues.join(', ')}
              </div>
            )}
          </div>
        )}
      </main>

      {/* Bottom Scene-Aware Control Bar */}
      <footer
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '0 16px',
          background: '#161b27',
          borderTop: '1px solid #263044',
          gap: 12,
          overflowX: 'auto',
          fontSize: 12,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexShrink: 0 }}>
          {scene.clips?.map((clip) => {
            const selected = activeClip === clip.id;
            return (
              <button
                key={clip.id}
                onClick={() => {
                  setActiveClip(clip.id);
                  setNightBlend(0);
                  if (viewMode === 'live' && scene.actorId) {
                    stageRef.current?.sendPacket({
                      cmd: 'playActorClip',
                      actor_id: scene.actorId,
                      clip_id: clip.id,
                    });
                  }
                }}
                style={{
                  background: selected ? '#4d6bfe' : '#222b3e',
                  color: '#fff',
                  border: `1px solid ${selected ? '#89a1ff' : '#35415c'}`,
                  borderRadius: 6,
                  padding: '6px 12px',
                  cursor: 'pointer',
                }}
              >
                {clip.label}
              </button>
            );
          })}

          {scene.presets?.map((preset) => {
            const selected = activePreset === preset.id && !tourPlaying;
            return (
              <button
                key={preset.id}
                onClick={() => {
                  setActivePreset(preset.id);
                  setTourPlaying(false);
                  stageRef.current?.sendPacket({ cmd: 'selectPreset', id: preset.id });
                }}
                style={{
                  background: selected ? '#8b3a2b' : '#222b3e',
                  color: '#e6dfd1',
                  border: `1px solid ${selected ? '#c76853' : '#35415c'}`,
                  borderRadius: 6,
                  padding: '6px 10px',
                  cursor: 'pointer',
                }}
              >
                {preset.label}
              </button>
            );
          })}

          {scene.tourGif && (
            <button
              onClick={() => {
                const next = !tourPlaying;
                setTourPlaying(next);
                stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: next });
              }}
              style={{
                background: tourPlaying ? '#8b3a2b' : '#222b3e',
                color: '#fff',
                border: '1px solid #485678',
                borderRadius: 6,
                padding: '6px 10px',
                cursor: 'pointer',
              }}
            >
              {tourPlaying ? '停止展卷' : '自动展卷'}
            </button>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 14, flexShrink: 0 }}>
          <label style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <span>昼夜</span>
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={nightBlend}
              onChange={(e) => {
                const v = Number(e.target.value);
                setNightBlend(v);
                stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: v });
              }}
            />
          </label>

          <label style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <span>倍速 {timeScale.toFixed(1)}x</span>
            <input
              type="range"
              min={0.25}
              max={3}
              step={0.25}
              value={timeScale}
              onChange={(e) => {
                const s = Number(e.target.value);
                setTimeScale(s);
                stageRef.current?.sendPacket({ cmd: 'setTimeScale', scale: s });
              }}
            />
          </label>

          <button
            onClick={() => setPaused((p) => !p)}
            style={{
              background: '#222b3e',
              color: '#fff',
              border: '1px solid #35415c',
              borderRadius: 6,
              padding: '6px 12px',
              cursor: 'pointer',
            }}
          >
            {paused ? '继续' : '暂停'}
          </button>
        </div>
      </footer>
    </div>
  );
};
