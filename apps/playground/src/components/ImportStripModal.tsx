import React, { useState } from 'react';
import type { VoxelSource } from '@voxlet/core';
import { loadSpriteStackFromImage } from '@voxlet/web';
import { Upload, X } from 'lucide-react';

interface ImportStripModalProps {
  onClose: () => void;
  onImportSource: (source: Extract<VoxelSource, { kind: 'rgba-slices' }>, asNewPart: boolean) => void;
}

export const ImportStripModal: React.FC<ImportStripModalProps> = ({
  onClose,
  onImportSource,
}) => {
  const [imageEl, setImageEl] = useState<HTMLImageElement | null>(null);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [imgSize, setImgSize] = useState<{ w: number; h: number } | null>(null);
  const [sliceWidth, setSliceWidth] = useState<number>(16);
  const [sliceHeight, setSliceHeight] = useState<number>(16);
  const [sliceCount, setSliceCount] = useState<number>(16);
  const [direction, setDirection] = useState<'vertical' | 'horizontal'>('vertical');
  const [bottomToTop, setBottomToTop] = useState<boolean>(true);
  const [asNewPart, setAsNewPart] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const handleFileChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setError(null);

    const url = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      const w = img.naturalWidth;
      const h = img.naturalHeight;
      setImageEl(img);
      setPreviewUrl(url);
      setImgSize({ w, h });
      if (h >= w) {
        setDirection('vertical');
        setSliceWidth(w);
        setSliceHeight(w);
        setSliceCount(Math.max(1, Math.floor(h / w)));
      } else {
        setDirection('horizontal');
        setSliceWidth(h);
        setSliceHeight(h);
        setSliceCount(Math.max(1, Math.floor(w / h)));
      }
    };
    img.onerror = () => {
      setError('无法读取图片文件，请选择有效的 PNG/WebP 叠片条带图。');
    };
    img.src = url;
  };

  const handleImport = () => {
    if (!imageEl) {
      setError('请先选择一张 PNG 叠片条带图。');
      return;
    }
    try {
      const source = loadSpriteStackFromImage(imageEl, {
        sliceWidth: Math.max(1, sliceWidth),
        sliceHeight: Math.max(1, sliceHeight),
        sliceCount: Math.max(1, sliceCount),
        direction,
        bottomToTop,
      });
      onImportSource(source, asNewPart);
      onClose();
    } catch (err) {
      setError((err as Error).message);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="panel-head">
          <span>导入 PNG 叠片条带 (Sprite Stack Strip)</span>
          <button type="button" className="chip-btn" onClick={onClose}>
            <X size={12} />
          </button>
        </div>

        <div style={{ padding: 14, display: 'flex', flexDirection: 'column', gap: 12 }}>
          <label className="strip-upload-box">
            <Upload size={16} />
            <span>选择 PNG / WebP 叠片条带图片</span>
            <input
              type="file"
              accept="image/png,image/webp,image/*"
              style={{ display: 'none' }}
              onChange={handleFileChange}
            />
          </label>

          {previewUrl && imgSize && (
            <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
              <img
                src={previewUrl}
                alt="Sprite strip preview"
                style={{
                  maxHeight: 110,
                  maxWidth: 220,
                  imageRendering: 'pixelated',
                  border: '1px solid var(--border)',
                  borderRadius: 4,
                  background: '#111',
                }}
              />
              <div className="mono" style={{ fontSize: 11, color: '#a1a1aa' }}>
                原图尺寸：{imgSize.w} × {imgSize.h}px
              </div>
            </div>
          )}

          <div className="kf-grid">
            <label className="kf-field">
              <span>切片宽 W</span>
              <input
                type="number"
                min={1}
                value={sliceWidth}
                onChange={(e) => setSliceWidth(Math.max(1, Number(e.target.value)))}
              />
            </label>
            <label className="kf-field">
              <span>切片深 D</span>
              <input
                type="number"
                min={1}
                value={sliceHeight}
                onChange={(e) => setSliceHeight(Math.max(1, Number(e.target.value)))}
              />
            </label>
            <label className="kf-field">
              <span>切片层数 H</span>
              <input
                type="number"
                min={1}
                value={sliceCount}
                onChange={(e) => setSliceCount(Math.max(1, Number(e.target.value)))}
              />
            </label>
          </div>

          <div style={{ display: 'flex', gap: 14, alignItems: 'center', flexWrap: 'wrap' }}>
            <label className="kf-field" style={{ minWidth: 130 }}>
              <span>排列方向</span>
              <select
                className="studio-select"
                value={direction}
                onChange={(e) => setDirection(e.target.value as 'vertical' | 'horizontal')}
              >
                <option value="vertical">vertical (纵向堆叠)</option>
                <option value="horizontal">horizontal (横向堆叠)</option>
              </select>
            </label>

            <label className="emissive-toggle" style={{ marginTop: 12 }}>
              <input
                type="checkbox"
                checked={bottomToTop}
                onChange={(e) => setBottomToTop(e.target.checked)}
              />
              <span>从下到上堆叠 (bottomToTop)</span>
            </label>

            <label className="emissive-toggle" style={{ marginTop: 12 }}>
              <input
                type="checkbox"
                checked={asNewPart}
                onChange={(e) => setAsNewPart(e.target.checked)}
              />
              <span>作为新部件导入</span>
            </label>
          </div>

          {error && (
            <div className="mono" style={{ fontSize: 11, color: '#f87171' }}>
              {error}
            </div>
          )}

          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="chip-btn" onClick={onClose}>
              取消
            </button>
            <button type="button" className="chip-btn active" onClick={handleImport}>
              导入到画布
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
