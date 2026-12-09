import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  ActorRigSpec,
  EvaluatedFrame,
  MotionClip,
  RenderMode,
  RenderStyleOptions,
  RigPartSpec,
  ThemeMode,
  ViewCamera,
  VoxelDimensions,
  VoxelSource,
} from '@voxlet/core';
import type { VoxletCanvasHandle } from '@voxlet/web';
import { Check, Copy, Download, FilePlus2, ImagePlus, Link2, Upload, X } from 'lucide-react';
import { ImportStripModal } from './components/ImportStripModal';
import { InspectorPanel } from './components/InspectorPanel';
import { SliceModelerPanel } from './components/SliceModelerPanel';
import { TimelinePanel } from './components/TimelinePanel';
import { ViewportStage } from './components/ViewportStage';
import {
  cloneVoxelSource,
  countRigVoxels,
  createBlankClip,
  createBlankIndexedSource,
  createBlankPart,
  createBlankRig,
  getPartFrameSource,
  mergeMotionIntoRig,
  parseStudioImportJson,
  resizeIndexedSource,
  serializeClipToMotionJson,
  serializeRigToJson,
} from './studioState';

function downloadTextFile(filename: string, content: string): void {
  const blob = new Blob([content], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

export const App: React.FC = () => {
  const [rig, setRig] = useState<ActorRigSpec>(() =>
    createBlankRig({ width: 16, depth: 16, height: 16 })
  );
  const [activePartId, setActivePartId] = useState<string>('body');
  const [activeFrameId, setActiveFrameId] = useState<string>('f0');
  const [activeClipId, setActiveClipId] = useState<string>('clip_1');

  const [camera, setCamera] = useState<ViewCamera>({
    yaw: 0,
    pitchScale: 0.26,
    sliceSpacing: 1,
    zoom: 1,
    roll: 0,
  });
  const [renderStyle, setRenderStyle] = useState<RenderStyleOptions>({
    outline: { color: '#0b1020', width: 1 },
    depthShading: false,
  });

  const [theme, setTheme] = useState<ThemeMode>('dark');
  const [renderMode, setRenderMode] = useState<RenderMode>('stack');
  const [paused, setPaused] = useState<boolean>(false);
  const [scrubTimeMs, setScrubTimeMs] = useState<number | null>(null);
  const [speedScale, setSpeedScale] = useState<number>(1);
  const [frameSample, setFrameSample] = useState<EvaluatedFrame | null>(null);
  const [fps, setFps] = useState<number>(60);

  const [stripModalOpen, setStripModalOpen] = useState<boolean>(false);
  const [jsonModalMode, setJsonModalMode] = useState<'import' | 'export' | null>(null);
  const [exportKind, setExportKind] = useState<'asset' | 'motion'>('asset');
  const [jsonBuffer, setJsonBuffer] = useState<string>('');
  const [urlInput, setUrlInput] = useState<string>('');
  const [jsonError, setJsonError] = useState<string | null>(null);
  const [copiedJson, setCopiedJson] = useState<boolean>(false);
  const [statusNotice, setStatusNotice] = useState<string | null>(null);

  const canvasRef = useRef<VoxletCanvasHandle | null>(null);
  const parts = rig.parts ?? [];
  const clips = useMemo(() => Object.values(rig.clips ?? {}), [rig.clips]);
  const activeClip =
    rig.clips?.[activeClipId] ?? clips[0] ?? createBlankClip('clip_1', 'Motion 1');

  const totalVoxels = useMemo(() => countRigVoxels(rig), [rig]);

  const applyImportedText = useCallback((rawText: string) => {
    const parsed = parseStudioImportJson(rawText);
    if (parsed.kind === 'motion') {
      setRig((prev) => mergeMotionIntoRig(prev, parsed.clip));
      setActiveClipId(parsed.clip.id);
      setScrubTimeMs(null);
      setStatusNotice(`已合并动作: ${parsed.clip.name || parsed.clip.id}`);
      return;
    }
    const nextRig = parsed.rig;
    setRig(nextRig);
    const firstPart = nextRig.parts?.[0];
    if (firstPart) {
      setActivePartId(firstPart.id);
      setActiveFrameId(
        firstPart.model.defaultFrameId ?? Object.keys(firstPart.model.frames ?? {})[0] ?? 'f0'
      );
    }
    const nextClipId = parsed.defaultClipId ?? Object.keys(nextRig.clips ?? {})[0];
    if (nextClipId) setActiveClipId(nextClipId);
    setScrubTimeMs(null);
    setStatusNotice(`已加载资产: ${nextRig.name ?? nextRig.id}`);
  }, []);

  const loadFromUrl = useCallback(
    async (targetUrl: string) => {
      const resp = await fetch(targetUrl);
      if (!resp.ok) {
        throw new Error(`HTTP ${resp.status} (${targetUrl})`);
      }
      const text = await resp.text();
      applyImportedText(text);
    },
    [applyImportedText]
  );

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const assetUrl = params.get('asset');
    const motionUrl = params.get('motion');
    if (!assetUrl && !motionUrl) return;

    (async () => {
      try {
        if (assetUrl) await loadFromUrl(assetUrl);
        if (motionUrl) await loadFromUrl(motionUrl);
      } catch (err) {
        setStatusNotice(`URL 加载失败: ${(err as Error).message}`);
      }
    })();
  }, [loadFromUrl]);

  const handleNewBlank = () => {
    const fresh = createBlankRig({ width: 16, depth: 16, height: 16 });
    setRig(fresh);
    setActivePartId('body');
    setActiveFrameId('f0');
    setActiveClipId('clip_1');
    setScrubTimeMs(null);
    setStatusNotice(null);
  };

  const handleSelectPart = (partId: string) => {
    setActivePartId(partId);
    const p = parts.find((item) => item.id === partId);
    if (p) {
      const fId = p.model.defaultFrameId ?? Object.keys(p.model.frames ?? {})[0] ?? 'f0';
      setActiveFrameId(fId);
    }
  };

  const handleAddPart = () => {
    let idx = parts.length + 1;
    let id = `part_${idx}`;
    while (parts.some((p) => p.id === id)) {
      idx++;
      id = `part_${idx}`;
    }
    const newPart = createBlankPart(
      id,
      { width: 16, depth: 16, height: 16 },
      activePartId || undefined
    );
    setRig((prev) => ({
      ...prev,
      parts: [...(prev.parts ?? []), newPart],
    }));
    setActivePartId(id);
    setActiveFrameId('f0');
  };

  const handleDeletePart = (partId: string) => {
    if (parts.length <= 1) return;
    const nextParts = parts
      .filter((p) => p.id !== partId)
      .map((p) => (p.parentId === partId ? { ...p, parentId: undefined } : p));
    setRig((prev) => ({ ...prev, parts: nextParts }));
    if (activePartId === partId && nextParts[0]) {
      handleSelectPart(nextParts[0].id);
    }
  };

  const handleAddFrame = () => {
    const part = parts.find((p) => p.id === activePartId);
    if (!part) return;
    const frames = { ...(part.model.frames ?? {}) };
    let idx = Object.keys(frames).length;
    let nextId = `f${idx}`;
    while (frames[nextId]) {
      idx++;
      nextId = `f${idx}`;
    }
    const { source } = getPartFrameSource(part, activeFrameId);
    frames[nextId] = source ? cloneVoxelSource(source) : createBlankIndexedSource();
    setRig((prev) => ({
      ...prev,
      parts: (prev.parts ?? []).map((p) =>
        p.id === part.id ? { ...p, model: { ...p.model, frames } } : p
      ),
    }));
    setActiveFrameId(nextId);
  };

  const handleDeleteFrame = (frameId: string) => {
    const part = parts.find((p) => p.id === activePartId);
    if (!part || !part.model.frames) return;
    const keys = Object.keys(part.model.frames);
    if (keys.length <= 1) return;
    const nextFrames = { ...part.model.frames };
    delete nextFrames[frameId];
    const fallback = Object.keys(nextFrames)[0];
    setRig((prev) => ({
      ...prev,
      parts: (prev.parts ?? []).map((p) =>
        p.id === part.id
          ? {
              ...p,
              model: {
                ...p.model,
                defaultFrameId: p.model.defaultFrameId === frameId ? fallback : p.model.defaultFrameId,
                frames: nextFrames,
              },
            }
          : p
      ),
    }));
    setActiveFrameId(fallback);
  };

  const handleUpdatePartSource = (partId: string, frameId: string, nextSource: VoxelSource) => {
    setRig((prev) => ({
      ...prev,
      parts: (prev.parts ?? []).map((p) => {
        if (p.id !== partId) return p;
        return {
          ...p,
          model: {
            ...p.model,
            defaultFrameId: p.model.defaultFrameId ?? frameId,
            frames: {
              ...(p.model.frames ?? {}),
              [frameId]: nextSource,
            },
          },
        };
      }),
    }));
  };

  const handleUpdatePartMeta = (partId: string, updater: (p: RigPartSpec) => RigPartSpec) => {
    setRig((prev) => ({
      ...prev,
      parts: (prev.parts ?? []).map((p) => (p.id === partId ? updater(p) : p)),
    }));
  };

  const handleResizePartDimensions = (partId: string, dims: VoxelDimensions) => {
    const part = parts.find((p) => p.id === partId);
    if (!part) return;
    const frames = { ...(part.model.frames ?? {}) };
    const { frameId, source } = getPartFrameSource(part, activeFrameId);
    if (source?.kind === 'indexed-slices') {
      frames[frameId] = resizeIndexedSource(source, dims);
    } else {
      frames[frameId] = createBlankIndexedSource(dims);
    }
    setRig((prev) => ({
      ...prev,
      parts: (prev.parts ?? []).map((p) =>
        p.id === partId ? { ...p, model: { ...p.model, frames } } : p
      ),
    }));
  };

  const handleImportStripSource = (
    source: Extract<VoxelSource, { kind: 'rgba-slices' }>,
    asNewPart: boolean
  ) => {
    if (asNewPart) {
      let idx = parts.length + 1;
      let id = `strip_${idx}`;
      while (parts.some((p) => p.id === id)) {
        idx++;
        id = `strip_${idx}`;
      }
      const newPart: RigPartSpec = {
        id,
        offset: { x: 0, y: 0, z: 0 },
        zBias: 0,
        model: {
          id: `${id}-model`,
          name: id,
          defaultFrameId: 'f0',
          frames: { f0: source },
        },
      };
      setRig((prev) => ({ ...prev, parts: [...(prev.parts ?? []), newPart] }));
      setActivePartId(id);
      setActiveFrameId('f0');
    } else {
      handleUpdatePartSource(activePartId, activeFrameId, source);
    }
  };

  const handleAddClip = () => {
    let idx = clips.length + 1;
    let id = `clip_${idx}`;
    while (rig.clips?.[id]) {
      idx++;
      id = `clip_${idx}`;
    }
    const nextClip = createBlankClip(id, `Motion ${idx}`);
    setRig((prev) => ({
      ...prev,
      clips: { ...(prev.clips ?? {}), [id]: nextClip },
    }));
    setActiveClipId(id);
    setScrubTimeMs(null);
  };

  const handleDeleteClip = (clipId: string) => {
    if (clips.length <= 1) return;
    const nextClips = { ...(rig.clips ?? {}) };
    delete nextClips[clipId];
    const nextId = Object.keys(nextClips)[0];
    setRig((prev) => ({ ...prev, clips: nextClips }));
    if (nextId) setActiveClipId(nextId);
  };

  const handleUpdateClip = (nextClip: MotionClip) => {
    setRig((prev) => ({
      ...prev,
      clips: { ...(prev.clips ?? {}), [nextClip.id]: nextClip },
    }));
  };

  const handleOpenExportJson = () => {
    setJsonError(null);
    setExportKind('asset');
    setJsonBuffer(serializeRigToJson(rig, activeClip.id));
    setJsonModalMode('export');
  };

  const handleSwitchExportKind = (kind: 'asset' | 'motion') => {
    setExportKind(kind);
    setJsonBuffer(
      kind === 'asset'
        ? serializeRigToJson(rig, activeClip.id)
        : serializeClipToMotionJson(activeClip)
    );
  };

  const handleOpenImportJson = () => {
    setJsonError(null);
    setJsonBuffer('');
    setUrlInput('');
    setJsonModalMode('import');
  };

  const handleApplyJsonImport = () => {
    try {
      applyImportedText(jsonBuffer);
      setJsonModalMode(null);
    } catch (err) {
      setJsonError((err as Error).message);
    }
  };

  const handleFetchFromUrl = async () => {
    if (!urlInput.trim()) return;
    setJsonError(null);
    try {
      await loadFromUrl(urlInput.trim());
      setJsonModalMode(null);
    } catch (err) {
      setJsonError((err as Error).message);
    }
  };

  const handleDropOnShell = async (e: React.DragEvent<HTMLDivElement>) => {
    const file = e.dataTransfer.files?.[0];
    if (!file) return;
    if (!file.name.endsWith('.json')) return;
    e.preventDefault();
    try {
      const text = await file.text();
      applyImportedText(text);
    } catch (err) {
      setStatusNotice(`拖放导入失败: ${(err as Error).message}`);
    }
  };

  return (
    <div
      className="studio-shell"
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes('Files')) e.preventDefault();
      }}
      onDrop={handleDropOnShell}
    >
      <header className="topbar">
        <div className="topbar-left">
          <div className="brand-mark">
            <span className="brand-cube">V</span>
            <span>Voxlet Studio</span>
          </div>
          <input
            className="studio-input"
            style={{ width: 170 }}
            value={rig.name ?? rig.id}
            onChange={(e) => setRig((prev) => ({ ...prev, name: e.target.value }))}
            title="资产名称"
          />
          <button type="button" className="chip-btn" onClick={handleNewBlank}>
            <FilePlus2 size={12} />
            <span>新建空白</span>
          </button>
          <button type="button" className="chip-btn" onClick={() => setStripModalOpen(true)}>
            <ImagePlus size={12} />
            <span>导入 PNG 叠片</span>
          </button>
        </div>

        <div className="topbar-center">
          <span className="status-badge pass mono">
            OPEN ENGINE · {parts.length} parts · {totalVoxels} voxels
          </span>
          {statusNotice && (
            <span className="status-badge warn mono">
              <span>{statusNotice}</span>
              <button type="button" className="icon-mini-btn" onClick={() => setStatusNotice(null)}>
                <X size={10} />
              </button>
            </span>
          )}
        </div>

        <div className="topbar-right">
          <button type="button" className="chip-btn" onClick={handleOpenImportJson}>
            <Upload size={12} />
            <span>导入资产/动作</span>
          </button>
          <button type="button" className="chip-btn" onClick={handleOpenExportJson}>
            <Download size={12} />
            <span>导出资产</span>
          </button>
        </div>
      </header>

      <div className="workspace-main">
        <SliceModelerPanel
          parts={parts}
          activePartId={activePartId}
          activeFrameId={activeFrameId}
          onSelectPart={handleSelectPart}
          onAddPart={handleAddPart}
          onDeletePart={handleDeletePart}
          onSelectFrame={setActiveFrameId}
          onAddFrame={handleAddFrame}
          onDeleteFrame={handleDeleteFrame}
          onUpdatePartSource={handleUpdatePartSource}
          onOpenImportStrip={() => setStripModalOpen(true)}
        />

        <ViewportStage
          canvasRef={canvasRef}
          rig={rig}
          camera={camera}
          renderStyle={renderStyle}
          theme={theme}
          renderMode={renderMode}
          reduceMotion={false}
          paused={paused}
          scrubTimeMs={scrubTimeMs}
          speedScale={speedScale}
          ampScale={1}
          overrideClip={activeClip}
          frameSample={frameSample}
          fps={fps}
          totalVoxels={totalVoxels}
          onFrameSample={(frame, nextFps) => {
            setFrameSample(frame);
            setFps(nextFps);
          }}
          onToggleRenderMode={() => setRenderMode((m) => (m === 'stack' ? 'flat' : 'stack'))}
          onToggleTheme={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
          onTogglePause={() => setPaused((p) => !p)}
          onSpeedChange={setSpeedScale}
          onOpenImportStrip={() => setStripModalOpen(true)}
        />

        <InspectorPanel
          rig={rig}
          activePartId={activePartId}
          activeFrameId={activeFrameId}
          camera={camera}
          renderStyle={renderStyle}
          onUpdatePartMeta={handleUpdatePartMeta}
          onResizePartDimensions={handleResizePartDimensions}
          onChangeCamera={setCamera}
          onChangeRenderStyle={setRenderStyle}
          onResetView={() => {
            setCamera({ yaw: 0, pitchScale: 0.26, sliceSpacing: 1, zoom: 1, roll: 0 });
            canvasRef.current?.resetTurntable();
          }}
        />
      </div>

      <TimelinePanel
        clips={clips}
        activeClip={activeClip}
        parts={parts}
        frameSample={frameSample}
        scrubTimeMs={scrubTimeMs}
        onSelectClip={(id) => {
          setActiveClipId(id);
          setScrubTimeMs(null);
        }}
        onAddClip={handleAddClip}
        onDeleteClip={handleDeleteClip}
        onUpdateClip={handleUpdateClip}
        onScrubTime={setScrubTimeMs}
      />

      {stripModalOpen && (
        <ImportStripModal
          onClose={() => setStripModalOpen(false)}
          onImportSource={handleImportStripSource}
        />
      )}

      {jsonModalMode && (
        <div className="modal-backdrop" onClick={() => setJsonModalMode(null)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="panel-head">
              <span>
                {jsonModalMode === 'export'
                  ? exportKind === 'asset'
                    ? '导出便携资产包 (*.voxlet.json)'
                    : '导出独立动作包 (*.motion.json)'
                  : '导入 .voxlet.json / .motion.json / URL'}
              </span>
              <button type="button" className="chip-btn" onClick={() => setJsonModalMode(null)}>
                关闭
              </button>
            </div>
            <div style={{ padding: 12, display: 'flex', flexDirection: 'column', gap: 10 }}>
              {jsonModalMode === 'export' ? (
                <div style={{ display: 'flex', gap: 6 }}>
                  <button
                    type="button"
                    className={`chip-btn ${exportKind === 'asset' ? 'active' : ''}`}
                    onClick={() => handleSwitchExportKind('asset')}
                  >
                    完整资产包 (.voxlet.json)
                  </button>
                  <button
                    type="button"
                    className={`chip-btn ${exportKind === 'motion' ? 'active' : ''}`}
                    onClick={() => handleSwitchExportKind('motion')}
                  >
                    仅当前动作 (.motion.json)
                  </button>
                </div>
              ) : (
                <div style={{ display: 'flex', gap: 6 }}>
                  <input
                    className="studio-input"
                    style={{ flex: 1 }}
                    value={urlInput}
                    onChange={(e) => setUrlInput(e.target.value)}
                    placeholder="输入远程 .voxlet.json 或 .motion.json URL..."
                  />
                  <button type="button" className="chip-btn" onClick={handleFetchFromUrl}>
                    <Link2 size={12} />
                    <span>URL 加载</span>
                  </button>
                </div>
              )}

              <textarea
                className="modal-textarea"
                value={jsonBuffer}
                readOnly={jsonModalMode === 'export'}
                onChange={(e) => setJsonBuffer(e.target.value)}
                placeholder="粘贴 .voxlet.json / .motion.json，或直接把文件拖进工作台窗口..."
              />
              {jsonError && (
                <div className="mono" style={{ fontSize: 11, color: '#f87171' }}>
                  {jsonError}
                </div>
              )}
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                {jsonModalMode === 'export' ? (
                  <>
                    <button
                      type="button"
                      className="chip-btn"
                      onClick={() => {
                        const slug = (rig.id || 'asset').replace(/[^a-z0-9-_]/gi, '-');
                        const filename =
                          exportKind === 'asset'
                            ? `${slug}.voxlet.json`
                            : `${activeClip.id}.motion.json`;
                        downloadTextFile(filename, jsonBuffer);
                      }}
                    >
                      <Download size={12} />
                      <span>
                        下载 {exportKind === 'asset' ? '.voxlet.json' : '.motion.json'}
                      </span>
                    </button>
                    <button
                      type="button"
                      className="chip-btn active"
                      onClick={() => {
                        navigator.clipboard?.writeText(jsonBuffer);
                        setCopiedJson(true);
                        setTimeout(() => setCopiedJson(false), 1200);
                      }}
                    >
                      {copiedJson ? <Check size={12} /> : <Copy size={12} />}
                      <span>{copiedJson ? '已复制' : '复制 JSON'}</span>
                    </button>
                  </>
                ) : (
                  <button type="button" className="chip-btn active" onClick={handleApplyJsonImport}>
                    导入到工作台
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
