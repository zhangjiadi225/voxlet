import React, { useEffect, useRef, useState } from 'react';
import type { RigPartSpec, VoxelSource } from '@voxlet/core';
import {
  ChevronDown,
  ChevronUp,
  Copy,
  Eraser,
  FlipHorizontal2,
  FlipVertical2,
  Layers,
  Plus,
  Sparkles,
  Trash2,
} from 'lucide-react';
import {
  createBlankIndexedSource,
  getPartFrameSource,
  nextPaletteKey,
} from '../studioState';

interface SliceModelerPanelProps {
  parts: RigPartSpec[];
  activePartId: string;
  activeFrameId: string;
  onSelectPart: (partId: string) => void;
  onAddPart: () => void;
  onDeletePart: (partId: string) => void;
  onSelectFrame: (frameId: string) => void;
  onAddFrame: () => void;
  onDeleteFrame: (frameId: string) => void;
  onUpdatePartSource: (partId: string, frameId: string, nextSource: VoxelSource) => void;
  onOpenImportStrip: () => void;
}

export const SliceModelerPanel: React.FC<SliceModelerPanelProps> = ({
  parts,
  activePartId,
  activeFrameId,
  onSelectPart,
  onAddPart,
  onDeletePart,
  onSelectFrame,
  onAddFrame,
  onDeleteFrame,
  onUpdatePartSource,
  onOpenImportStrip,
}) => {
  const activePart = parts.find((p) => p.id === activePartId) ?? parts[0];
  const { frameId, source } = activePart
    ? getPartFrameSource(activePart, activeFrameId)
    : { frameId: 'f0', source: null };

  const height =
    source && source.kind !== 'ortho-views' ? source.dimensions.height : 16;
  const width =
    source && source.kind !== 'ortho-views' ? source.dimensions.width : 16;
  const depth =
    source && source.kind !== 'ortho-views' ? source.dimensions.depth : 16;

  const [activeZ, setActiveZ] = useState<number>(0);
  const [brush, setBrush] = useState<string>('a');
  const [mirrorX, setMirrorX] = useState<boolean>(false);
  const [mirrorY, setMirrorY] = useState<boolean>(false);
  const [onionSkin, setOnionSkin] = useState<boolean>(true);
  const paintingRef = useRef<boolean>(false);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const clampedZ = Math.max(0, Math.min(height - 1, activeZ));
  useEffect(() => {
    if (activeZ >= height) setActiveZ(Math.max(0, height - 1));
  }, [activeZ, height]);

  const indexedSource = source?.kind === 'indexed-slices' ? source : null;
  const rgbaSource = source?.kind === 'rgba-slices' ? source : null;
  const frameKeys = activePart ? Object.keys(activePart.model.frames ?? {}) : ['f0'];

  useEffect(() => {
    if (indexedSource && brush !== '.' && !indexedSource.palette[brush]) {
      const firstKey = Object.keys(indexedSource.palette)[0];
      setBrush(firstKey ?? '.');
    }
  }, [indexedSource, brush]);

  // Draw current Z slice (plus optional Z-1 onion skin) onto interactive slice canvas
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const displaySize = 272;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = displaySize * dpr;
    canvas.height = displaySize * dpr;
    canvas.style.width = `${displaySize}px`;
    canvas.style.height = `${displaySize}px`;

    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, displaySize, displaySize);

    const maxSide = Math.max(width, depth);
    const cellPx = displaySize / maxSide;
    const offX = (displaySize - width * cellPx) * 0.5;
    const offY = (displaySize - depth * cellPx) * 0.5;

    // Checkerboard background inside active W×D bounds
    for (let y = 0; y < depth; y++) {
      for (let x = 0; x < width; x++) {
        ctx.fillStyle = (x + y) % 2 === 0 ? '#121216' : '#17171c';
        ctx.fillRect(offX + x * cellPx, offY + y * cellPx, cellPx, cellPx);
      }
    }

    if (indexedSource) {
      // Onion skin from Z - 1
      if (onionSkin && clampedZ > 0) {
        const prevSlice = indexedSource.slices[clampedZ - 1] ?? [];
        ctx.save();
        ctx.globalAlpha = 0.25;
        for (let y = 0; y < depth; y++) {
          const row = prevSlice[y] ?? '';
          for (let x = 0; x < width; x++) {
            const ch = row[x] ?? '.';
            if (ch === '.' || ch === ' ') continue;
            ctx.fillStyle = indexedSource.palette[ch] ?? '#a1a1aa';
            ctx.fillRect(offX + x * cellPx, offY + y * cellPx, cellPx, cellPx);
          }
        }
        ctx.restore();
      }

      // Active Z slice
      const curSlice = indexedSource.slices[clampedZ] ?? [];
      for (let y = 0; y < depth; y++) {
        const row = curSlice[y] ?? '';
        for (let x = 0; x < width; x++) {
          const ch = row[x] ?? '.';
          if (ch === '.' || ch === ' ') continue;
          ctx.fillStyle = indexedSource.palette[ch] ?? '#e4e4e7';
          ctx.fillRect(offX + x * cellPx, offY + y * cellPx, cellPx, cellPx);
        }
      }
    } else if (rgbaSource) {
      const sliceBytes = width * depth * 4;
      const start = clampedZ * sliceBytes;
      for (let y = 0; y < depth; y++) {
        for (let x = 0; x < width; x++) {
          const idx = start + (y * width + x) * 4;
          const a = rgbaSource.rgba[idx + 3] ?? 0;
          if (a === 0) continue;
          ctx.fillStyle = `rgba(${rgbaSource.rgba[idx]},${rgbaSource.rgba[idx + 1]},${rgbaSource.rgba[idx + 2]},${a / 255})`;
          ctx.fillRect(offX + x * cellPx, offY + y * cellPx, cellPx, cellPx);
        }
      }
    }

    // Subtle grid lines & mirror guides
    if (cellPx >= 6) {
      ctx.strokeStyle = 'rgba(255,255,255,0.06)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (let x = 0; x <= width; x++) {
        const gx = Math.round(offX + x * cellPx) + 0.5;
        ctx.moveTo(gx, offY);
        ctx.lineTo(gx, offY + depth * cellPx);
      }
      for (let y = 0; y <= depth; y++) {
        const gy = Math.round(offY + y * cellPx) + 0.5;
        ctx.moveTo(offX, gy);
        ctx.lineTo(offX + width * cellPx, gy);
      }
      ctx.stroke();
    }

    if (mirrorX) {
      ctx.strokeStyle = 'rgba(245, 158, 11, 0.55)';
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      const mx = offX + (width * cellPx) * 0.5;
      ctx.moveTo(mx, offY);
      ctx.lineTo(mx, offY + depth * cellPx);
      ctx.stroke();
      ctx.setLineDash([]);
    }
    if (mirrorY) {
      ctx.strokeStyle = 'rgba(56, 189, 248, 0.55)';
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      const my = offY + (depth * cellPx) * 0.5;
      ctx.moveTo(offX, my);
      ctx.lineTo(offX + width * cellPx, my);
      ctx.stroke();
      ctx.setLineDash([]);
    }
  }, [indexedSource, rgbaSource, width, depth, clampedZ, onionSkin, mirrorX, mirrorY]);

  const paintAtClient = (clientX: number, clientY: number, forceErase = false) => {
    if (!indexedSource || !activePart || !canvasRef.current) return;
    const rect = canvasRef.current.getBoundingClientRect();
    const displaySize = rect.width;
    const maxSide = Math.max(width, depth);
    const cellPx = displaySize / maxSide;
    const offX = (displaySize - width * cellPx) * 0.5;
    const offY = (displaySize - depth * cellPx) * 0.5;

    const vx = Math.floor((clientX - rect.left - offX) / cellPx);
    const vy = Math.floor((clientY - rect.top - offY) / cellPx);
    if (vx < 0 || vx >= width || vy < 0 || vy >= depth) return;

    const symbol = forceErase ? '.' : brush;
    const nextSlices = indexedSource.slices.map((layer, z) =>
      z === clampedZ ? [...layer] : layer
    );
    const slice = nextSlices[clampedZ];

    const coords: Array<[number, number]> = [[vx, vy]];
    if (mirrorX) coords.push([width - 1 - vx, vy]);
    if (mirrorY) coords.push([vx, depth - 1 - vy]);
    if (mirrorX && mirrorY) coords.push([width - 1 - vx, depth - 1 - vy]);

    let changed = false;
    for (const [cx, cy] of coords) {
      const rowChars = (slice[cy] ?? '.'.repeat(width)).split('');
      if (rowChars[cx] !== symbol) {
        rowChars[cx] = symbol;
        slice[cy] = rowChars.join('');
        changed = true;
      }
    }
    if (!changed) return;

    onUpdatePartSource(activePart.id, frameId, {
      ...indexedSource,
      slices: nextSlices,
    });
  };

  const handleClearLayer = () => {
    if (!indexedSource || !activePart) return;
    const nextSlices = indexedSource.slices.map((layer, z) =>
      z === clampedZ ? Array.from({ length: depth }, () => '.'.repeat(width)) : layer
    );
    onUpdatePartSource(activePart.id, frameId, {
      ...indexedSource,
      slices: nextSlices,
    });
  };

  const handleCopyBelow = () => {
    if (!indexedSource || !activePart || clampedZ <= 0) return;
    const below = indexedSource.slices[clampedZ - 1] ?? [];
    const nextSlices = indexedSource.slices.map((layer, z) =>
      z === clampedZ ? [...below] : layer
    );
    onUpdatePartSource(activePart.id, frameId, {
      ...indexedSource,
      slices: nextSlices,
    });
  };

  const handleAddColor = () => {
    if (!indexedSource || !activePart) return;
    const key = nextPaletteKey(indexedSource.palette);
    const hue = (Object.keys(indexedSource.palette).length * 47) % 360;
    const newHex = hslToHex(hue, 75, 58);
    onUpdatePartSource(activePart.id, frameId, {
      ...indexedSource,
      palette: { ...indexedSource.palette, [key]: newHex },
    });
    setBrush(key);
  };

  const handleUpdateColor = (key: string, hex: string) => {
    if (!indexedSource || !activePart) return;
    onUpdatePartSource(activePart.id, frameId, {
      ...indexedSource,
      palette: { ...indexedSource.palette, [key]: hex },
    });
  };

  const handleToggleEmissive = (key: string) => {
    if (!indexedSource || !activePart) return;
    const cur = new Set(indexedSource.emissiveKeys ?? []);
    if (cur.has(key)) cur.delete(key);
    else cur.add(key);
    onUpdatePartSource(activePart.id, frameId, {
      ...indexedSource,
      emissiveKeys: Array.from(cur),
    });
  };

  const handleConvertRgbaToBlankIndexed = () => {
    if (!activePart) return;
    onUpdatePartSource(activePart.id, frameId, createBlankIndexedSource({ width, depth, height }));
  };

  return (
    <aside className="panel panel-left">
      <div className="panel-head">
        <span>Slice Modeler · 部件与切片</span>
        <span className="mono">{width}×{depth}×{height}</span>
      </div>

      <div className="panel-scroll">
        {/* Parts Outliner */}
        <div className="section-box">
          <div className="section-title">
            <span>部件树 (Rig Parts · {parts.length})</span>
            <button type="button" className="chip-btn" onClick={onAddPart}>
              <Plus size={11} />
              <span>部件</span>
            </button>
          </div>
          <div className="outliner-list">
            {parts.map((part) => {
              const selected = part.id === activePart?.id;
              return (
                <div
                  key={part.id}
                  className={`outliner-item ${selected ? 'active' : ''}`}
                  onClick={() => onSelectPart(part.id)}
                >
                  <span className="mono">
                    {part.parentId ? `└ ${part.id}` : part.id}
                  </span>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                    <span className="mono" style={{ fontSize: 10, color: '#9b9ba6' }}>
                      {part.parentId ? `← ${part.parentId}` : 'root'}
                    </span>
                    {parts.length > 1 && (
                      <button
                        type="button"
                        className="icon-mini-btn"
                        title="删除部件"
                        onClick={(e) => {
                          e.stopPropagation();
                          onDeletePart(part.id);
                        }}
                      >
                        <Trash2 size={11} />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        {/* Slice Frames */}
        <div className="section-box">
          <div className="section-title">
            <span>切片帧 (Frames · {frameKeys.length})</span>
            <div style={{ display: 'flex', gap: 4 }}>
              <button type="button" className="chip-btn" onClick={onAddFrame} title="克隆当前帧为新切片帧">
                <Plus size={11} />
                <span>帧</span>
              </button>
              {frameKeys.length > 1 && (
                <button
                  type="button"
                  className="chip-btn"
                  onClick={() => onDeleteFrame(frameId)}
                  title="删除当前帧"
                >
                  <Trash2 size={11} />
                </button>
              )}
            </div>
          </div>
          <div className="brush-bar">
            {frameKeys.map((fk) => (
              <button
                key={fk}
                type="button"
                className={`chip-btn ${fk === frameId ? 'active' : ''}`}
                onClick={() => onSelectFrame(fk)}
              >
                <span className="mono">{fk}</span>
              </button>
            ))}
          </div>
        </div>

        {/* Z-Layer Controls & Interactive Slice Canvas */}
        <div className="section-box">
          <div className="section-title">
            <span>Z 切片层 ({clampedZ} / {height - 1})</span>
            <div style={{ display: 'flex', gap: 4 }}>
              <button
                type="button"
                className={`chip-btn ${onionSkin ? 'active' : ''}`}
                onClick={() => setOnionSkin((v) => !v)}
                title="洋葱皮显示 Z-1 层"
              >
                <Layers size={11} />
                <span>洋葱皮</span>
              </button>
              <button
                type="button"
                className={`chip-btn accent-orange ${mirrorX ? 'active' : ''}`}
                onClick={() => setMirrorX((v) => !v)}
                title="X 镜像"
              >
                <FlipHorizontal2 size={11} />
              </button>
              <button
                type="button"
                className={`chip-btn ${mirrorY ? 'active' : ''}`}
                onClick={() => setMirrorY((v) => !v)}
                title="Y 镜像"
              >
                <FlipVertical2 size={11} />
              </button>
            </div>
          </div>

          <div className="z-nav-row">
            <button
              type="button"
              className="chip-btn"
              onClick={() => setActiveZ((z) => Math.max(0, z - 1))}
            >
              <ChevronDown size={12} />
            </button>
            <input
              type="range"
              min={0}
              max={Math.max(0, height - 1)}
              value={clampedZ}
              onChange={(e) => setActiveZ(Number(e.target.value))}
            />
            <button
              type="button"
              className="chip-btn"
              onClick={() => setActiveZ((z) => Math.min(height - 1, z + 1))}
            >
              <ChevronUp size={12} />
            </button>
          </div>

          {rgbaSource ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div className="rgba-badge mono">
                RGBA Strip ({width}×{depth}×{height}) · 只读条带预览
              </div>
              <canvas ref={canvasRef} className="slice-canvas" />
              <div style={{ display: 'flex', gap: 6 }}>
                <button type="button" className="chip-btn" onClick={onOpenImportStrip}>
                  重新导入条带
                </button>
                <button type="button" className="chip-btn" onClick={handleConvertRgbaToBlankIndexed}>
                  转为空白可画切片
                </button>
              </div>
            </div>
          ) : (
            <>
              <canvas
                ref={canvasRef}
                className="slice-canvas"
                onContextMenu={(e) => e.preventDefault()}
                onPointerDown={(e) => {
                  paintingRef.current = true;
                  e.currentTarget.setPointerCapture(e.pointerId);
                  paintAtClient(e.clientX, e.clientY, e.button === 2);
                }}
                onPointerMove={(e) => {
                  if (!paintingRef.current) return;
                  paintAtClient(e.clientX, e.clientY, (e.buttons & 2) === 2);
                }}
                onPointerUp={() => {
                  paintingRef.current = false;
                }}
                onPointerCancel={() => {
                  paintingRef.current = false;
                }}
              />
              <div style={{ display: 'flex', gap: 6, justifyContent: 'space-between' }}>
                <button
                  type="button"
                  className="chip-btn"
                  disabled={clampedZ === 0}
                  onClick={handleCopyBelow}
                >
                  <Copy size={11} />
                  <span>复制 Z-1 层</span>
                </button>
                <button type="button" className="chip-btn" onClick={handleClearLayer}>
                  <Trash2 size={11} />
                  <span>清空本层</span>
                </button>
              </div>
            </>
          )}
        </div>

        {/* Open Palette */}
        {indexedSource && (
          <div className="section-box">
            <div className="section-title">
              <span>开放调色板 ({Object.keys(indexedSource.palette).length} 色)</span>
              <button type="button" className="chip-btn" onClick={handleAddColor}>
                <Plus size={11} />
                <span>加色</span>
              </button>
            </div>
            <div className="brush-bar">
              {Object.entries(indexedSource.palette).map(([key, hex]) => {
                const isEmissive = indexedSource.emissiveKeys?.includes(key);
                return (
                  <button
                    key={key}
                    type="button"
                    className={`brush-btn ${brush === key ? 'active' : ''}`}
                    onClick={() => setBrush(key)}
                    title={`槽位 ${key}${isEmissive ? ' (自发光)' : ''}`}
                  >
                    <span className="brush-swatch" style={{ background: hex }} />
                    <span className="mono">{key}</span>
                    {isEmissive && <Sparkles size={9} color="#fbbf24" />}
                  </button>
                );
              })}
              <button
                type="button"
                className={`brush-btn ${brush === '.' ? 'active' : ''}`}
                onClick={() => setBrush('.')}
              >
                <Eraser size={11} />
                <span>擦除</span>
              </button>
            </div>

            {brush !== '.' && indexedSource.palette[brush] && (
              <div className="color-edit-row">
                <input
                  type="color"
                  value={indexedSource.palette[brush]}
                  onChange={(e) => handleUpdateColor(brush, e.target.value)}
                />
                <span className="mono" style={{ fontSize: 11 }}>
                  槽位 {brush} · {indexedSource.palette[brush]}
                </span>
                <label className="emissive-toggle">
                  <input
                    type="checkbox"
                    checked={indexedSource.emissiveKeys?.includes(brush) ?? false}
                    onChange={() => handleToggleEmissive(brush)}
                  />
                  <span>自发光</span>
                </label>
              </div>
            )}
          </div>
        )}
      </div>
    </aside>
  );
};

function hslToHex(h: number, s: number, l: number): string {
  const sNorm = s / 100;
  const lNorm = l / 100;
  const a = sNorm * Math.min(lNorm, 1 - lNorm);
  const f = (n: number) => {
    const k = (n + h / 30) % 12;
    const color = lNorm - a * Math.max(Math.min(k - 3, 9 - k, 1), -1);
    return Math.round(255 * color)
      .toString(16)
      .padStart(2, '0');
  };
  return `#${f(0)}${f(8)}${f(4)}`;
}
