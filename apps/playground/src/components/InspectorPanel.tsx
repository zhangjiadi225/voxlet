import React, { useEffect, useMemo, useState } from 'react';
import {
  validateActorRig,
  type ActorRigSpec,
  type RenderStyleOptions,
  type RigPartSpec,
  type ViewCamera,
  type VoxelDimensions,
} from '@voxlet/core';
import { CheckCircle2, AlertTriangle, RotateCcw } from 'lucide-react';
import { getDescendantIds, getPartFrameSource } from '../studioState';

interface InspectorPanelProps {
  rig: ActorRigSpec;
  activePartId: string;
  activeFrameId: string;
  camera: ViewCamera;
  renderStyle: RenderStyleOptions;
  onUpdatePartMeta: (partId: string, updater: (p: RigPartSpec) => RigPartSpec) => void;
  onResizePartDimensions: (partId: string, dims: VoxelDimensions) => void;
  onChangeCamera: (next: ViewCamera) => void;
  onChangeRenderStyle: (next: RenderStyleOptions) => void;
  onResetView: () => void;
}

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  rig,
  activePartId,
  activeFrameId,
  camera,
  renderStyle,
  onUpdatePartMeta,
  onResizePartDimensions,
  onChangeCamera,
  onChangeRenderStyle,
  onResetView,
}) => {
  const parts = rig.parts ?? [];
  const activePart = parts.find((p) => p.id === activePartId) ?? parts[0];
  const { source } = activePart
    ? getPartFrameSource(activePart, activeFrameId)
    : { source: null };

  const curDims: VoxelDimensions =
    source && source.kind !== 'ortho-views'
      ? source.dimensions
      : { width: 16, depth: 16, height: 16 };

  const [dimW, setDimW] = useState(curDims.width);
  const [dimD, setDimD] = useState(curDims.depth);
  const [dimH, setDimH] = useState(curDims.height);

  useEffect(() => {
    setDimW(curDims.width);
    setDimD(curDims.depth);
    setDimH(curDims.height);
  }, [curDims.width, curDims.depth, curDims.height, activePartId, activeFrameId]);

  const blockedParents = useMemo(
    () => (activePart ? getDescendantIds(parts, activePart.id) : new Set<string>()),
    [parts, activePart]
  );

  const rigReport = useMemo(() => validateActorRig(rig, 'freeform'), [rig]);

  const outlineEnabled = renderStyle.outline !== false;
  const outlineColor =
    typeof renderStyle.outline === 'object' ? renderStyle.outline.color : '#09090b';
  const outlineWidth =
    typeof renderStyle.outline === 'object' ? renderStyle.outline.width : 1.5;

  const shadowEnabled = renderStyle.shadow !== false;
  const shadowOpacity =
    typeof renderStyle.shadow === 'object' && renderStyle.shadow.opacity !== undefined
      ? renderStyle.shadow.opacity
      : 1;

  const depthShadingEnabled = renderStyle.depthShading !== false;

  return (
    <aside className="panel panel-right">
      <div className="panel-head">
        <span>Inspector · 部件 / 镜头 / 风格</span>
        <span className="mono">{activePart?.id ?? 'none'}</span>
      </div>

      <div className="panel-scroll">
        {/* Active Part Transform & Dimensions */}
        {activePart && (
          <div className="section-box">
            <div className="section-title">
              <span>部件属性 ({activePart.id})</span>
              <span className="mono" style={{ fontSize: 10 }}>
                {curDims.width}×{curDims.depth}×{curDims.height}
              </span>
            </div>

            <label className="kf-field">
              <span>父级部件 (parentId)</span>
              <select
                className="studio-select"
                value={activePart.parentId ?? ''}
                onChange={(e) =>
                  onUpdatePartMeta(activePart.id, (p) => ({
                    ...p,
                    parentId: e.target.value || undefined,
                  }))
                }
              >
                <option value="">(无 — 挂载到根节点)</option>
                {parts
                  .filter((p) => !blockedParents.has(p.id))
                  .map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.id}
                    </option>
                  ))}
              </select>
            </label>

            <div className="kf-grid">
              <label className="kf-field">
                <span>offset X</span>
                <input
                  type="number"
                  step="0.5"
                  value={activePart.offset.x}
                  onChange={(e) =>
                    onUpdatePartMeta(activePart.id, (p) => ({
                      ...p,
                      offset: { ...p.offset, x: Number(e.target.value) },
                    }))
                  }
                />
              </label>
              <label className="kf-field">
                <span>offset Y</span>
                <input
                  type="number"
                  step="0.5"
                  value={activePart.offset.y}
                  onChange={(e) =>
                    onUpdatePartMeta(activePart.id, (p) => ({
                      ...p,
                      offset: { ...p.offset, y: Number(e.target.value) },
                    }))
                  }
                />
              </label>
              <label className="kf-field">
                <span>offset Z</span>
                <input
                  type="number"
                  step="0.5"
                  value={activePart.offset.z}
                  onChange={(e) =>
                    onUpdatePartMeta(activePart.id, (p) => ({
                      ...p,
                      offset: { ...p.offset, z: Number(e.target.value) },
                    }))
                  }
                />
              </label>
            </div>

            <div className="section-title" style={{ marginTop: 4 }}>
              <span>体素尺寸 (W × D × H)</span>
              <div style={{ display: 'flex', gap: 4 }}>
                {[8, 16, 24, 32].map((n) => (
                  <button
                    key={n}
                    type="button"
                    className="chip-btn"
                    style={{ padding: '2px 5px', fontSize: 10 }}
                    onClick={() => {
                      setDimW(n);
                      setDimD(n);
                      setDimH(n);
                      onResizePartDimensions(activePart.id, { width: n, depth: n, height: n });
                    }}
                  >
                    {n}³
                  </button>
                ))}
              </div>
            </div>

            <div className="kf-grid">
              <label className="kf-field">
                <span>宽 W</span>
                <input
                  type="number"
                  min={1}
                  max={96}
                  value={dimW}
                  onChange={(e) => setDimW(Number(e.target.value))}
                />
              </label>
              <label className="kf-field">
                <span>深 D</span>
                <input
                  type="number"
                  min={1}
                  max={96}
                  value={dimD}
                  onChange={(e) => setDimD(Number(e.target.value))}
                />
              </label>
              <label className="kf-field">
                <span>高 H</span>
                <input
                  type="number"
                  min={1}
                  max={96}
                  value={dimH}
                  onChange={(e) => setDimH(Number(e.target.value))}
                />
              </label>
            </div>
            <button
              type="button"
              className="chip-btn"
              onClick={() =>
                onResizePartDimensions(activePart.id, { width: dimW, depth: dimD, height: dimH })
              }
            >
              应用尺寸调整
            </button>
          </div>
        )}

        {/* ViewCamera Controls */}
        <div className="section-box">
          <div className="section-title">
            <span>自由视角 (ViewCamera)</span>
            <button type="button" className="chip-btn" onClick={onResetView}>
              <RotateCcw size={11} />
              <span>重置</span>
            </button>
          </div>

          <label className="slider-row">
            <span>俯仰 pitch</span>
            <input
              type="range"
              min="0.15"
              max="1"
              step="0.02"
              value={camera.pitchScale ?? 0.68}
              onChange={(e) => onChangeCamera({ ...camera, pitchScale: Number(e.target.value) })}
            />
            <span className="mono">{(camera.pitchScale ?? 0.68).toFixed(2)}</span>
          </label>

          <label className="slider-row">
            <span>层距 spacing</span>
            <input
              type="range"
              min="0.4"
              max="2.2"
              step="0.05"
              value={camera.sliceSpacing ?? 1}
              onChange={(e) => onChangeCamera({ ...camera, sliceSpacing: Number(e.target.value) })}
            />
            <span className="mono">{(camera.sliceSpacing ?? 1).toFixed(2)}</span>
          </label>

          <label className="slider-row">
            <span>缩放 zoom</span>
            <input
              type="range"
              min="0.5"
              max="2.4"
              step="0.05"
              value={camera.zoom ?? 1}
              onChange={(e) => onChangeCamera({ ...camera, zoom: Number(e.target.value) })}
            />
            <span className="mono">{(camera.zoom ?? 1).toFixed(2)}</span>
          </label>

          <label className="slider-row">
            <span>滚转 roll</span>
            <input
              type="range"
              min="-0.8"
              max="0.8"
              step="0.02"
              value={camera.roll ?? 0}
              onChange={(e) => onChangeCamera({ ...camera, roll: Number(e.target.value) })}
            />
            <span className="mono">{(camera.roll ?? 0).toFixed(2)}</span>
          </label>
        </div>

        {/* Render Style Options */}
        <div className="section-box">
          <div className="section-title">
            <span>渲染风格 (RenderStyleOptions)</span>
          </div>

          <label className="slider-row">
            <span>子切片采样</span>
            <input
              type="range"
              min="0"
              max="5"
              step="1"
              value={renderStyle.subSliceSteps ?? 0}
              onChange={(e) => {
                const val = Number(e.target.value);
                onChangeRenderStyle({ ...renderStyle, subSliceSteps: val === 0 ? undefined : val });
              }}
            />
            <span className="mono">
              {renderStyle.subSliceSteps ? `${renderStyle.subSliceSteps}x` : 'Auto'}
            </span>
          </label>

          <div className="style-toggle-row">
            <label className="emissive-toggle">
              <input
                type="checkbox"
                checked={outlineEnabled}
                onChange={(e) =>
                  onChangeRenderStyle({
                    ...renderStyle,
                    outline: e.target.checked ? { color: outlineColor, width: outlineWidth } : false,
                  })
                }
              />
              <span>外描边</span>
            </label>
            {outlineEnabled && (
              <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                <input
                  type="color"
                  value={outlineColor}
                  onChange={(e) =>
                    onChangeRenderStyle({
                      ...renderStyle,
                      outline: { color: e.target.value, width: outlineWidth },
                    })
                  }
                />
                <input
                  type="number"
                  className="studio-input"
                  style={{ width: 52, padding: '2px 5px' }}
                  step="0.5"
                  min={0.5}
                  max={6}
                  value={outlineWidth}
                  onChange={(e) =>
                    onChangeRenderStyle({
                      ...renderStyle,
                      outline: { color: outlineColor, width: Number(e.target.value) },
                    })
                  }
                />
              </div>
            )}
          </div>

          <div className="style-toggle-row">
            <label className="emissive-toggle">
              <input
                type="checkbox"
                checked={shadowEnabled}
                onChange={(e) =>
                  onChangeRenderStyle({
                    ...renderStyle,
                    shadow: e.target.checked ? { color: 'rgba(0,0,0,0.45)', opacity: shadowOpacity } : false,
                  })
                }
              />
              <span>地面阴影</span>
            </label>
            {shadowEnabled && (
              <input
                type="range"
                style={{ width: 110, accentColor: '#38bdf8' }}
                min="0.1"
                max="1"
                step="0.05"
                value={shadowOpacity}
                onChange={(e) =>
                  onChangeRenderStyle({
                    ...renderStyle,
                    shadow: { color: 'rgba(0,0,0,0.45)', opacity: Number(e.target.value) },
                  })
                }
              />
            )}
          </div>

          <label className="emissive-toggle">
            <input
              type="checkbox"
              checked={depthShadingEnabled}
              onChange={(e) =>
                onChangeRenderStyle({
                  ...renderStyle,
                  depthShading: e.target.checked ? { min: 0.83, max: 1.05 } : false,
                })
              }
            />
            <span>高度明暗渐变 (Depth Shading)</span>
          </label>

          <label className="emissive-toggle">
            <input
              type="checkbox"
              checked={Boolean(renderStyle.showSkeleton)}
              onChange={(e) =>
                onChangeRenderStyle({
                  ...renderStyle,
                  showSkeleton: e.target.checked,
                })
              }
            />
            <span>骨骼叠层 (Skeleton Overlay)</span>
          </label>
        </div>

        {/* Freeform Structure Check */}
        <div className="section-box">
          <div className="section-title">
            <span>结构校验 (freeform)</span>
            <span className={`status-badge ${rigReport.valid ? 'pass' : 'warn'}`}>
              {rigReport.valid ? <CheckCircle2 size={11} /> : <AlertTriangle size={11} />}
              <span>{rigReport.valid ? '结构正常' : '发现错误'}</span>
            </span>
          </div>
          {!rigReport.valid && (
            <div className="mono" style={{ fontSize: 10, color: '#fbbf24' }}>
              {rigReport.errors.join(' | ')}
            </div>
          )}
        </div>
      </div>
    </aside>
  );
};
