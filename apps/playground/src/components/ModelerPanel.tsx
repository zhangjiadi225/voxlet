import React, { useMemo, useState } from 'react';
import {
  carveVoxelStack,
  type GeometryReport,
  type PaletteSlots,
  type PixelCell,
  type VoxelViews,
} from '@voxlet/core';
import { RotateCcw } from 'lucide-react';

interface ModelerPanelProps {
  views: VoxelViews;
  palette: PaletteSlots;
  geometryReport: GeometryReport;
  onPaintCell: (view: keyof VoxelViews, x: number, y: number, brush: PixelCell, mirrorX: boolean) => void;
  onResetViews: () => void;
}

const BRUSHES: Array<{ id: PixelCell; label: string }> = [
  { id: 'o', label: 'o 轮廓' },
  { id: 'b', label: 'b 主体' },
  { id: 's', label: 's 暗面' },
  { id: 'h', label: 'h 高光' },
  { id: 'a', label: 'a 点缀' },
  { id: 'e', label: 'e 眼睛' },
  { id: '.', label: '. 擦除' },
];

type ViewTab = 'quad' | keyof VoxelViews | 'slice';

export const ModelerPanel: React.FC<ModelerPanelProps> = ({
  views,
  palette,
  geometryReport,
  onPaintCell,
  onResetViews,
}) => {
  const [brush, setBrush] = useState<PixelCell>('b');
  const [mirrorX, setMirrorX] = useState(true);
  const [viewTab, setViewTab] = useState<ViewTab>('quad');
  const [sliceZ, setSliceZ] = useState(8);
  const [painting, setPainting] = useState(false);

  const carved = useMemo(() => carveVoxelStack(views), [views]);

  const paintAt = (viewKey: keyof VoxelViews, x: number, y: number) => {
    onPaintCell(viewKey, x, y, brush, mirrorX && viewKey !== 'side');
  };

  const renderGrid = (
    rows: string[],
    title: string,
    editableKey: keyof VoxelViews | null,
    keyHint: string
  ) => (
    <div className="view-card" key={keyHint}>
      <div className="view-label mono">
        <span>{title}</span>
        {editableKey && (
          <span>
            {Math.round(geometryReport.viewIoU[editableKey] * 100)}% IoU
          </span>
        )}
      </div>
      <div
        className="pixel-grid"
        style={{ width: viewTab === 'quad' ? 124 : 244 }}
        onPointerLeave={() => setPainting(false)}
        onPointerUp={() => setPainting(false)}
      >
        {rows.map((row, y) =>
          row
            .padEnd(16, '.')
            .slice(0, 16)
            .split('')
            .map((cell, x) => {
              const fill =
                cell === '.'
                  ? (x + y) % 2 === 0
                    ? '#141418'
                    : '#18181d'
                  : palette[cell as keyof PaletteSlots] ?? palette.b;
              return (
                <div
                  key={`${x}-${y}`}
                  className="pixel-cell"
                  style={{ background: fill }}
                  onPointerDown={(e) => {
                    if (!editableKey) return;
                    e.preventDefault();
                    setPainting(true);
                    paintAt(editableKey, x, y);
                  }}
                  onPointerEnter={() => {
                    if (painting && editableKey) paintAt(editableKey, x, y);
                  }}
                />
              );
            })
        )}
      </div>
    </div>
  );

  return (
    <aside className="panel panel-left">
      <div className="panel-head">
        <span>4-View Voxel Modeler</span>
        <button className="chip-btn" onClick={onResetViews} title="恢复角色初始四视图">
          <RotateCcw size={11} />
          <span>重置</span>
        </button>
      </div>
      <div className="panel-scroll">
        <div className="section-box">
          <div className="section-title">
            <span>视图模式</span>
            <button
              className={`chip-btn accent-orange ${mirrorX ? 'active' : ''}`}
              onClick={() => setMirrorX((v) => !v)}
              type="button"
            >
              X 轴镜像 {mirrorX ? 'ON' : 'OFF'}
            </button>
          </div>
          <div className="brush-bar">
            {(
              [
                ['quad', '四视图 Quad'],
                ['front', 'Front'],
                ['back', 'Back'],
                ['side', 'Side'],
                ['top', 'Top'],
                ['slice', '切片 Z'],
              ] as Array<[ViewTab, string]>
            ).map(([tab, label]) => (
              <button
                key={tab}
                type="button"
                className={`chip-btn ${viewTab === tab ? 'active' : ''}`}
                onClick={() => setViewTab(tab)}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="section-box">
          <div className="section-title">
            <span>语义色画笔 (Palette Slots)</span>
          </div>
          <div className="brush-bar">
            {BRUSHES.map((b) => (
              <button
                key={b.id}
                type="button"
                className={`brush-btn ${brush === b.id ? 'active' : ''}`}
                onClick={() => setBrush(b.id)}
              >
                <span
                  className="brush-swatch"
                  style={{
                    background: b.id === '.' ? 'transparent' : palette[b.id],
                  }}
                />
                <span className="mono">{b.label}</span>
              </button>
            ))}
          </div>
        </div>

        {viewTab === 'quad' ? (
          <div className="quad-grid">
            {renderGrid(views.front, 'FRONT (+Y)', 'front', 'front')}
            {renderGrid(views.back, 'BACK (-Y)', 'back', 'back')}
            {renderGrid(views.side, 'SIDE (+X)', 'side', 'side')}
            {renderGrid(views.top, 'TOP (+Z)', 'top', 'top')}
          </div>
        ) : viewTab === 'slice' ? (
          <div className="section-box">
            <div className="slider-row">
              <span>Slice Z</span>
              <input
                type="range"
                min={0}
                max={15}
                value={sliceZ}
                onChange={(e) => setSliceZ(Number(e.target.value))}
              />
              <span className="mono">Z={sliceZ}</span>
            </div>
            {renderGrid(carved.slices[sliceZ], `SLICE Z=${sliceZ} (只读雕刻层)`, null, `z-${sliceZ}`)}
          </div>
        ) : (
          renderGrid(views[viewTab], viewTab.toUpperCase(), viewTab, `single-${viewTab}`)
        )}

        <div className="section-box">
          <div className="section-title">
            <span>实时几何质检 (carveVoxelStack)</span>
            <span className={`status-badge ${geometryReport.valid ? 'pass' : 'warn'}`}>
              {geometryReport.valid ? 'PASS' : 'CHECK'}
            </span>
          </div>
          <div className="quad-grid mono" style={{ fontSize: 11 }}>
            <div>平均 IoU: {(geometryReport.meanIoU * 100).toFixed(1)}%</div>
            <div>体素数: {geometryReport.totalVoxels}</div>
            <div>孤立噪点: {geometryReport.strayVoxelCount}</div>
            <div>24pt 占满: {(geometryReport.occupancyRatio * 100).toFixed(0)}%</div>
          </div>
          {(geometryReport.errors.length > 0 || geometryReport.warnings.length > 0) && (
            <div style={{ fontSize: 11, color: '#fbbf24', lineHeight: 1.4 }}>
              {[...geometryReport.errors, ...geometryReport.warnings][0]}
            </div>
          )}
        </div>
      </div>
    </aside>
  );
};
