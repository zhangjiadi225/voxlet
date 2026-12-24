import React, { useRef, useState } from 'react';
import {
  VoxletStage,
  type VoxletEngineEvent,
  type VoxletStageHandle,
  type WasmVoxletModule,
} from '@voxlet/web';

const PRESETS = [
  { id: 'rainbow_bridge_climax', label: '汴水虹桥·落桅中心' },
  { id: 'full_scroll_overview', label: '清明上河·长卷全景' },
  { id: 'sunyang_wine_tavern', label: '孙羊正店·彩楼新酒' },
  { id: 'east_willow_towpath', label: '汴堤垂柳·逆水拉纤' },
];

export const App: React.FC = () => {
  const stageRef = useRef<VoxletStageHandle | null>(null);
  const [fps, setFps] = useState(60);
  const [paused, setPaused] = useState(false);
  const [tourPlaying, setTourPlaying] = useState(false);
  const [nightBlend, setNightBlend] = useState(0);
  const [timeScale, setTimeScale] = useState(1);
  const [bundleBytes, setBundleBytes] = useState<Uint8Array | null>(null);
  const [activeCues, setActiveCues] = useState<string[]>([]);
  const [statusText, setStatusText] = useState<string>('加载 qingming-rainbow-bridge.vxc ...');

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

  return (
    <div style={{ display: 'grid', gridTemplateRows: '52px 1fr', height: '100vh', width: '100vw' }}>
      <header
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '0 16px',
          background: '#171c28',
          borderBottom: '1px solid #283044',
          gap: 12,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <strong style={{ color: '#e6c88c', letterSpacing: 0.5 }}>VOXLET GPU STUDIO</strong>
          <span style={{ fontSize: 12, color: '#9aa5bc' }}>{statusText}</span>
          {activeCues.length > 0 && (
            <span
              style={{
                fontSize: 11,
                padding: '2px 8px',
                borderRadius: 99,
                background: '#5e2320',
                color: '#ffd2a6',
              }}
            >
              剧情触发: {activeCues.join(', ')}
            </span>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 10, fontSize: 12 }}>
          {PRESETS.map((p) => (
            <button
              key={p.id}
              onClick={() => {
                setTourPlaying(false);
                stageRef.current?.sendPacket({ cmd: 'selectPreset', id: p.id });
              }}
              style={{
                background: '#232b3d',
                color: '#e6dfd1',
                border: '1px solid #35415c',
                borderRadius: 6,
                padding: '5px 10px',
                cursor: 'pointer',
              }}
            >
              {p.label}
            </button>
          ))}

          <button
            onClick={() => {
              const next = !tourPlaying;
              setTourPlaying(next);
              stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: next });
            }}
            style={{
              background: tourPlaying ? '#8b3a2b' : '#232b3d',
              color: '#fff',
              border: '1px solid #485678',
              borderRadius: 6,
              padding: '5px 10px',
              cursor: 'pointer',
            }}
          >
            {tourPlaying ? '停止展卷' : '自动展卷'}
          </button>

          <label style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <span>昼夜</span>
            <input
              type="range"
              min={0}
              max={1}
              step={0.02}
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
              background: '#232b3d',
              color: '#fff',
              border: '1px solid #35415c',
              borderRadius: 6,
              padding: '5px 10px',
              cursor: 'pointer',
            }}
          >
            {paused ? '继续' : '暂停'}
          </button>

          <label
            style={{
              background: '#2b364d',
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
              }}
            />
          </label>

          <span style={{ color: '#7dd3fc', fontVariantNumeric: 'tabular-nums' }}>{fps} FPS</span>
        </div>
      </header>

      <main style={{ position: 'relative', overflow: 'hidden' }}>
        <VoxletStage
          ref={stageRef}
          wasmModuleLoader={() => {
            const wasmEntryUrl = '/wasm/voxlet_ffi.js';
            return import(/* @vite-ignore */ wasmEntryUrl) as Promise<WasmVoxletModule>;
          }}
          bundleUrl="/qingming-rainbow-bridge.vxc"
          bundleBytes={bundleBytes}
          pixelUpscale={2}
          paused={paused}
          onEvents={handleEvents}
          onFpsSample={setFps}
          onError={(msg) => setStatusText(`GPU 错误: ${msg}`)}
        />
      </main>
    </div>
  );
};
