import React, { useEffect, useRef, useState } from 'react';
import { COLORS, Slider, Switch, cardTitleStyle, useI18n } from '../../../shared';
import { evaluateValidationAnchors, solveSimilarityFit } from './math';
import { imageReference } from './project';
import type { CalibrationViewEntry, ReferenceImageRef } from './types';

export interface CalibrationPanelProps {
  views: readonly CalibrationViewEntry[];
  activeViewId: string;
  onSelectView: (viewId: string) => void;
  onUpdateView: (viewId: string, patch: Partial<CalibrationViewEntry>) => void;
  onFitView: (viewId: string) => void;
  onToggleLock: (viewId: string) => void;
  onRelinkReference: (viewId: string, ref: ReferenceImageRef) => void;
}

export const CalibrationPanel: React.FC<CalibrationPanelProps> = ({
  views,
  activeViewId,
  onSelectView,
  onUpdateView,
  onFitView,
  onToggleLock,
  onRelinkReference,
}) => {
  const { tr } = useI18n();
  const pending = useRef(0);
  const [error, setError] = useState('');
  useEffect(() => () => { pending.current++; }, []);
  const active = views.find((v) => v.viewId === activeViewId) ?? views[0] ?? null;

  if (!active) {
    return (
      <section className="vx-card">
        <span style={cardTitleStyle}>{tr('Reference Calibration', '原画校准')}</span>
        <div style={{ fontSize: 11, color: COLORS.textTertiary }}>
          {tr('No calibration views configured.', '当前素材暂无校准视角。')}
        </div>
      </section>
    );
  }

  const fitResult = solveSimilarityFit(active.role, active.anchors);
  const residuals = active.fit
    ? evaluateValidationAnchors(active.anchors.filter(a => active.measured?.includes(a.id)), active.fit, active.camera.size[1])
    : [];

  const handleFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const request = ++pending.current;
    e.target.value = '';
    try {
      const image = await imageReference(file, file.name);
      if (request === pending.current) {
        setError('');
        onRelinkReference(active.viewId, image);
      } else if (image.previewUrl) URL.revokeObjectURL(image.previewUrl);
    } catch (reason) { if (request === pending.current) setError(String(reason)); }
  };

  return (
    <section className="vx-card" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
        <span style={cardTitleStyle}>{tr('Reference Calibration', '原画校准')}</span>
        <span
          className="vx-num"
          style={{
            fontSize: 10,
            color: active.role === 'holdout' ? COLORS.amber : COLORS.textTertiary,
          }}
        >
          {active.role === 'holdout'
            ? tr('Holdout (read-only)', '留出验收（禁拟合）')
            : tr('Fit View', '拟合视角')}
        </span>
      </div>

      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
        {views.map((v) => (
          <button
            key={v.viewId}
            type="button"
            className="vx-pill"
            data-active={v.viewId === active.viewId ? 'true' : 'false'}
            onClick={() => {
              onSelectView(v.viewId);
            }}
            style={{
              padding: '3px 7px',
              fontSize: 10.5,
              borderColor: v.role === 'holdout' ? COLORS.amber : undefined,
            }}
          >
            {v.yawDeg > 0 ? `+${v.yawDeg}°` : `${v.yawDeg}°`}
            {v.locked ? ' ·L' : ''}
          </button>
        ))}
      </div>

      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
        <span style={{ fontSize: 11.5, color: COLORS.textSecondary }}>
          {tr('Overlay Visible', '显示叠图')}
        </span>
        <Switch
          checked={active.visible}
          onChange={(visible) => onUpdateView(active.viewId, { visible })}
          ariaLabel={tr('Toggle calibration overlay', '开关参考叠图')}
        />
      </div>

      <div>
        <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, color: COLORS.textSecondary }}>
          <span>{tr('Opacity', '透明度')}</span>
          <span className="vx-num">{Math.round(active.opacity * 100)}%</span>
        </div>
        <Slider
          min={0}
          max={1}
          step={0.02}
          value={active.opacity}
          onChange={(opacity) => onUpdateView(active.viewId, { opacity })}
          ariaLabel={tr('Reference opacity', '参考图透明度')}
        />
      </div>

      <div style={{ fontSize: 10.5, color: COLORS.textSecondary }}>
        {active.reference ? (
          active.reference.missing ? (
            <span style={{ color: COLORS.amber }}>
              {tr('Missing reference image — relink to resume comparison.', '原画缺失 — 重新关联后恢复对照。')}
            </span>
          ) : (
            <span className="vx-num">
              {active.reference.name} · {active.reference.naturalWidth}×{active.reference.naturalHeight} · #{active.reference.contentId.slice(0, 8)}
            </span>
          )
        ) : (
          <span style={{ color: COLORS.textTertiary }}>
            {tr('No reference image attached (playback unaffected).', '未关联原画（不影响播放）。')}
          </span>
        )}
      </div>

      {error && <span role="alert">{error}</span>}
      <label className="vx-btn" style={{ justifyContent: 'center', cursor: 'pointer', fontSize: 11 }}>
        <span>{active.reference ? tr('Relink Image', '重联原画') : tr('Attach Image', '加载原画')}</span>
        <input type="file" accept="image/png,image/webp,image/jpeg" onChange={handleFile} hidden />
      </label>

      {active.role === 'fit' && <div style={{ fontSize: 10.5, color: COLORS.textSecondary }}>
        {tr('Drag blue markers to fit. Move amber markers to measure independent errors.',
            '拖动蓝点对齐，移动橙点独立测量误差。')}
      </div>}
      {active.role === 'fit' && <details>
        <summary>{tr('Image anchors', '原图锚点')} · {active.timeMs} ms</summary>
        {active.anchors.map(a => <div key={a.id} style={{display:'flex',alignItems:'center',gap:4,fontSize:10}}>
          <input type="checkbox" checked={a.visible} disabled={active.locked} aria-label={a.id + ' visible'}
            onChange={() => onUpdateView(active.viewId, { fit: null, anchors: active.anchors.map(x => x.id === a.id ? { ...x, visible: !a.visible } : x) })} />
          <span style={{flex:1}}>{a.id}</span>
          {(['x','y'] as const).map(k => <input key={k} type="number" className="vx-input" style={{width:60,padding:3}} aria-label={a.id + ' ' + k}
            value={Math.round(a.imagePx[k])} disabled={active.locked}
            onChange={e => {
              const value = e.target.valueAsNumber;
              if (Number.isFinite(value)) onUpdateView(active.viewId, { fit: null, anchors: active.anchors.map(x =>
                x.id === a.id ? { ...x, imagePx: { ...x.imagePx, [k]: value } } : x) });
            }} />)}
        </div>)}
      </details>}
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6 }}>
        <button
          type="button"
          className="vx-btn"
          disabled={active.locked || !active.reference?.previewUrl || active.role === 'holdout' || fitResult.fit === null}
          onClick={() => onFitView(active.viewId)}
          style={{ fontSize: 11 }}
        >
          {tr('Fit Anchors', '拟合锚点')}
        </button>
        <button
          type="button"
          className="vx-btn"
          disabled={!active.locked && (!active.reference?.previewUrl || active.role === 'holdout' || !active.fit || !fitResult.fit)}
          onClick={() => onToggleLock(active.viewId)}
          style={{ fontSize: 11 }}
        >
          {active.locked ? tr('Unlock New Rev', '解锁新修订') : tr('Lock View', '锁定配准')}
        </button>
      </div>

      {fitResult.issues.map((issue, idx) => (
        <div key={`${issue.code}-${idx}`} style={{ fontSize: 10.5, color: COLORS.amber }}>
          {tr(issue.message, issue.messageZh)}
        </div>
      ))}

      {residuals.length > 0 && (
        <div className="vx-num" style={{ fontSize: 10.5, color: COLORS.textSecondary }}>
          {residuals.map((r) => (
            <div key={r.anchorId}>
              {r.anchorId}: {r.errorPx.toFixed(2)} px ({(r.frameHeightRatio * 100).toFixed(2)}%)
            </div>
          ))}
        </div>
      )}

      <div style={{ fontSize: 10, color: COLORS.textTertiary, lineHeight: 1.45 }}>
        {tr(
          'Editor overlay only. Excluded from screenshots, video exports, QA frames, and runtime bundles.',
          '仅在编辑层显示，截图、视频导出、审核画面与运行包默认排除叠图与标记。'
        )}
      </div>
    </section>
  );
};
