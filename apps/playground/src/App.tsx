import React, { useCallback, useMemo, useRef, useState } from 'react';
import {
  BUILTIN_PACKS,
  BUILTIN_PALETTES,
  REST_POSE,
  UNIVERSAL_CLIPS,
  defaultRegistry,
  formatVoxletUri,
  validateCharacterGeometry,
  type CharacterSpec,
  type DualThemePalette,
  type EvaluatedFrame,
  type MotionClip,
  type PaletteSlots,
  type PixelCell,
  type RenderMode,
  type ThemeMode,
  type VoxelViews,
} from '@voxlet/core';
import type { VoxletCanvasHandle } from '@voxlet/web';
import { Check, Copy, Download, Upload } from 'lucide-react';
import { InspectorPanel } from './components/InspectorPanel';
import { ModelerPanel } from './components/ModelerPanel';
import { TimelinePanel } from './components/TimelinePanel';
import { ViewportStage } from './components/ViewportStage';

function cloneChar(c: CharacterSpec): CharacterSpec {
  return JSON.parse(JSON.stringify(c)) as CharacterSpec;
}

export const App: React.FC = () => {
  const initialChars = useMemo(() => {
    const map: Record<string, CharacterSpec> = {};
    Object.values(BUILTIN_PACKS).forEach((p) => {
      Object.values(p.characters).forEach((ch) => {
        map[`${p.id}/${ch.id}`] = cloneChar(ch);
      });
    });
    return map;
  }, []);

  const [characters, setCharacters] = useState<Record<string, CharacterSpec>>(initialChars);
  const [selectedKey, setSelectedKey] = useState<string>('pixel-buddy/catbot');
  const [palettes, setPalettes] = useState<Record<string, DualThemePalette>>(() =>
    JSON.parse(JSON.stringify(BUILTIN_PALETTES))
  );
  const [paletteId, setPaletteId] = useState<string>('ink');
  const [theme, setTheme] = useState<ThemeMode>('dark');
  const [stateId, setStateId] = useState<string>('idle');
  const [renderMode, setRenderMode] = useState<RenderMode>('stack');
  const [reduceMotion, setReduceMotion] = useState<boolean>(false);
  const [paused, setPaused] = useState<boolean>(false);
  const [scrubTimeMs, setScrubTimeMs] = useState<number | null>(null);
  const [speedScale, setSpeedScale] = useState<number>(1);
  const [ampScale, setAmpScale] = useState<number>(1);
  const [layerMute, setLayerMute] = useState<Partial<Record<'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5', boolean>>>({});

  const [globalClips, setGlobalClips] = useState<Record<string, MotionClip>>(() =>
    JSON.parse(JSON.stringify(UNIVERSAL_CLIPS))
  );
  const [activeClipId, setActiveClipId] = useState<string>('idle');
  const [previewOverrideClip, setPreviewOverrideClip] = useState<MotionClip | null>(null);

  const [frameSample, setFrameSample] = useState<EvaluatedFrame | null>(null);
  const [fps, setFps] = useState<number>(60);
  const [commandLog, setCommandLog] = useState<string[]>([]);
  const [copiedUri, setCopiedUri] = useState(false);

  const [modalMode, setModalMode] = useState<'import' | 'export' | null>(null);
  const [jsonBuffer, setJsonBuffer] = useState('');

  const viewportCanvasRef = useRef<VoxletCanvasHandle | null>(null);
  const currentChar = characters[selectedKey] ?? defaultRegistry.getCharacter('pixel-buddy', 'catbot');
  const currentPalette = palettes[paletteId] ?? palettes.ink;

  const geometryReport = useMemo(
    () => validateCharacterGeometry(currentChar.views),
    [currentChar.views]
  );

  const availableClips = useMemo(() => {
    const custom = Object.values(currentChar.customClips ?? {});
    return [...custom, ...Object.values(globalClips)];
  }, [currentChar.customClips, globalClips]);

  const activeClip =
    currentChar.customClips?.[activeClipId] ??
    globalClips[activeClipId] ??
    globalClips[stateId] ??
    globalClips.idle;

  const uri = formatVoxletUri({
    packId: currentChar.packId,
    charId: currentChar.id,
    paletteId,
  });

  const handleSelectCharacter = (key: string) => {
    setSelectedKey(key);
    const ch = characters[key];
    if (ch) {
      setPaletteId(ch.defaultPalette);
      setActiveClipId(ch.signatureCommands?.[0] ?? 'idle');
      setPreviewOverrideClip(null);
      setScrubTimeMs(null);
    }
  };

  const handlePaintCell = useCallback(
    (view: keyof VoxelViews, x: number, y: number, brush: PixelCell, mirrorX: boolean) => {
      setCharacters((prev) => {
        const cur = prev[selectedKey];
        if (!cur) return prev;
        const rows = [...cur.views[view]];
        const rowChars = rows[y].split('');
        rowChars[x] = brush;
        if (mirrorX) {
          const mx = 15 - x;
          rowChars[mx] = brush;
        }
        rows[y] = rowChars.join('');
        return {
          ...prev,
          [selectedKey]: {
            ...cur,
            views: { ...cur.views, [view]: rows },
          },
        };
      });
    },
    [selectedKey]
  );

  const handleResetViews = () => {
    const [packId, charId] = selectedKey.split('/');
    const orig = BUILTIN_PACKS[packId]?.characters[charId];
    if (!orig) return;
    setCharacters((prev) => ({
      ...prev,
      [selectedKey]: { ...prev[selectedKey], views: cloneChar(orig).views },
    }));
  };

  const handleSelectState = (nextState: string) => {
    setPreviewOverrideClip(null);
    setScrubTimeMs(null);
    setStateId(nextState);
    setActiveClipId(nextState);
    viewportCanvasRef.current?.setState(nextState);
    setCommandLog((prev) => [`state -> ${nextState}`, ...prev].slice(0, 12));
  };

  const handleDispatchCommand = (cmdId: string) => {
    setPreviewOverrideClip(null);
    setScrubTimeMs(null);
    setActiveClipId(cmdId);
    viewportCanvasRef.current?.dispatch(cmdId);
    setCommandLog((prev) => [`cmd -> ${cmdId}`, ...prev].slice(0, 12));
  };

  const handleRunSequence = (cmdIds: string[]) => {
    setPreviewOverrideClip(null);
    setScrubTimeMs(null);
    viewportCanvasRef.current?.runSequence(cmdIds);
    setCommandLog((prev) => [`seq -> ${cmdIds.join(' > ')}`, ...prev].slice(0, 12));
  };

  const handleCreateCustomClip = () => {
    const newId = `${currentChar.id}:custom_${Object.keys(currentChar.customClips ?? {}).length + 1}`;
    const newClip: MotionClip = {
      id: newId,
      name: `${currentChar.id} · 自定义动作`,
      mode: 'once',
      durationMs: 850,
      blendInMs: 110,
      blendOutMs: 160,
      expression: 'happy',
      prop: null,
      semanticColor: 'accent',
      keyframes: [
        { t: 0, ...REST_POSE, ease: 'easeOutCubic' },
        { t: 0.3, ...REST_POSE, dy: 0.7, scaleX: 1.16, scaleY: 0.82, ease: 'easeOutCubic' },
        { t: 0.6, ...REST_POSE, dy: -4.6, tilt: 0.14, scaleX: 0.92, scaleY: 1.14, ease: 'easeInOutSine' },
        { t: 1, ...REST_POSE, ease: 'easeOutCubic' },
      ],
      effects: [{ type: 'confetti', count: 8 }],
      reduceMotionPose: { ...REST_POSE },
    };
    setCharacters((prev) => ({
      ...prev,
      [selectedKey]: {
        ...prev[selectedKey],
        signatureCommands: [...(prev[selectedKey].signatureCommands ?? []), newId],
        customClips: { ...(prev[selectedKey].customClips ?? {}), [newId]: newClip },
      },
    }));
    setActiveClipId(newId);
    setPreviewOverrideClip(newClip);
  };

  const handleUpdateClip = (nextClip: MotionClip) => {
    if (currentChar.customClips?.[nextClip.id]) {
      setCharacters((prev) => ({
        ...prev,
        [selectedKey]: {
          ...prev[selectedKey],
          customClips: { ...(prev[selectedKey].customClips ?? {}), [nextClip.id]: nextClip },
        },
      }));
    } else {
      setGlobalClips((prev) => ({ ...prev, [nextClip.id]: nextClip }));
    }
    setPreviewOverrideClip(nextClip);
  };

  const handleOpenExport = () => {
    setJsonBuffer(
      JSON.stringify(
        {
          uri,
          character: currentChar,
          palette: currentPalette,
        },
        null,
        2
      )
    );
    setModalMode('export');
  };

  const handleApplyImport = () => {
    try {
      const parsed = JSON.parse(jsonBuffer) as {
        character?: CharacterSpec;
        palette?: DualThemePalette;
      };
      if (parsed.character && parsed.character.views) {
        const ch = parsed.character;
        const key = `${ch.packId || 'custom'}/${ch.id}`;
        setCharacters((prev) => ({ ...prev, [key]: ch }));
        setSelectedKey(key);
      }
      if (parsed.palette && parsed.palette.id) {
        setPalettes((prev) => ({ ...prev, [parsed.palette!.id]: parsed.palette! }));
        setPaletteId(parsed.palette.id);
      }
      setModalMode(null);
    } catch {
      // Keep modal open on invalid JSON
    }
  };

  return (
    <div className="studio-shell">
      <header className="topbar">
        <div className="topbar-left">
          <div className="brand-mark">
            <span className="brand-cube">V</span>
            <span>Voxlet Studio</span>
          </div>
          <select
            className="studio-select"
            value={selectedKey}
            onChange={(e) => handleSelectCharacter(e.target.value)}
          >
            {Object.entries(characters).map(([key, ch]) => (
              <option key={key} value={key}>
                {ch.packId} / {ch.name}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="chip-btn mono"
            onClick={() => {
              navigator.clipboard?.writeText(uri);
              setCopiedUri(true);
              setTimeout(() => setCopiedUri(false), 1400);
            }}
          >
            {copiedUri ? <Check size={11} color="#4ade80" /> : <Copy size={11} />}
            <span>{uri}</span>
          </button>
        </div>

        <div className="topbar-center">
          <span className={`status-badge ${geometryReport.valid ? 'pass' : 'warn'}`}>
            几何 IoU {(geometryReport.meanIoU * 100).toFixed(0)}% · 噪点 {geometryReport.strayVoxelCount}
          </span>
        </div>

        <div className="topbar-right">
          <button
            type="button"
            className={`chip-btn accent-orange ${reduceMotion ? 'active' : ''}`}
            onClick={() => setReduceMotion((v) => !v)}
          >
            <span>Reduce Motion: {reduceMotion ? 'ON' : 'OFF'}</span>
          </button>
          <button
            type="button"
            className="chip-btn"
            onClick={() => {
              setJsonBuffer('');
              setModalMode('import');
            }}
          >
            <Upload size={11} />
            <span>导入 JSON</span>
          </button>
          <button type="button" className="chip-btn active" onClick={handleOpenExport}>
            <Download size={11} />
            <span>导出资产包</span>
          </button>
        </div>
      </header>

      <div className="workspace-main">
        <ModelerPanel
          views={currentChar.views}
          palette={currentPalette[theme]}
          geometryReport={geometryReport}
          onPaintCell={handlePaintCell}
          onResetViews={handleResetViews}
        />

        <ViewportStage
          canvasRef={viewportCanvasRef}
          character={currentChar}
          lightPalette={currentPalette.light}
          darkPalette={currentPalette.dark}
          theme={theme}
          stateId={stateId}
          renderMode={renderMode}
          reduceMotion={reduceMotion}
          paused={paused}
          scrubTimeMs={scrubTimeMs}
          speedScale={speedScale}
          ampScale={ampScale}
          overrideClip={previewOverrideClip}
          layerMute={layerMute}
          frameSample={frameSample}
          fps={fps}
          onFrameSample={(f, curFps) => {
            setFrameSample(f);
            setFps(curFps);
          }}
          onToggleRenderMode={() => setRenderMode((m) => (m === 'stack' ? 'flat' : 'stack'))}
          onToggleTheme={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
          onTogglePause={() => setPaused((p) => !p)}
          onSpeedChange={setSpeedScale}
        />

        <InspectorPanel
          character={currentChar}
          stateId={stateId}
          paletteId={paletteId}
          theme={theme}
          lightPalette={currentPalette.light}
          darkPalette={currentPalette.dark}
          ampScale={ampScale}
          layerMute={layerMute}
          commandLog={commandLog}
          onSelectState={handleSelectState}
          onDispatchCommand={handleDispatchCommand}
          onRunSequence={handleRunSequence}
          onAmpScaleChange={setAmpScale}
          onToggleLayerMute={(layer) =>
            setLayerMute((prev) => ({ ...prev, [layer]: !prev[layer] }))
          }
          onSelectPalettePreset={(id) => setPaletteId(id)}
          onChangePaletteSlot={(slot, hex) =>
            setPalettes((prev) => ({
              ...prev,
              [paletteId]: {
                ...prev[paletteId],
                [theme]: { ...prev[paletteId][theme], [slot]: hex },
              },
            }))
          }
        />
      </div>

      <TimelinePanel
        availableClips={availableClips}
        activeClip={activeClip}
        scrubTimeMs={scrubTimeMs}
        onSelectClip={(id) => {
          setActiveClipId(id);
          if (currentChar.customClips?.[id]) {
            setPreviewOverrideClip(currentChar.customClips[id]);
          } else {
            setPreviewOverrideClip(null);
            setStateId(id);
            viewportCanvasRef.current?.setState(id);
          }
        }}
        onCreateCustomClip={handleCreateCustomClip}
        onUpdateClip={handleUpdateClip}
        onScrubTime={setScrubTimeMs}
        onPreviewClip={(clip) => {
          setScrubTimeMs(null);
          setPreviewOverrideClip(null);
          if (clip.mode === 'once') {
            viewportCanvasRef.current?.dispatch(clip.id);
          } else {
            viewportCanvasRef.current?.setState(clip.id);
          }
        }}
      />

      {modalMode && (
        <div className="modal-backdrop" onClick={() => setModalMode(null)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="panel-head">
              <span>{modalMode === 'export' ? '导出 Voxlet 角色资产 JSON' : '导入 Voxlet 角色 / 色板 JSON'}</span>
              <button className="chip-btn" onClick={() => setModalMode(null)}>
                关闭
              </button>
            </div>
            <div style={{ padding: 12, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <textarea
                className="modal-textarea"
                value={jsonBuffer}
                onChange={(e) => setJsonBuffer(e.target.value)}
                placeholder="粘贴 { character: ..., palette?: ... } JSON"
              />
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                {modalMode === 'export' ? (
                  <button
                    className="chip-btn active"
                    onClick={() => navigator.clipboard?.writeText(jsonBuffer)}
                  >
                    复制 JSON
                  </button>
                ) : (
                  <button className="chip-btn active" onClick={handleApplyImport}>
                    导入并应用到工作区
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
