import React, { useEffect, useState } from 'react';
import type { VoxletStageHandle, VoxletStagePerformance } from '@voxlet/web';
import { COLORS, MONO, cardTitleStyle, useI18n } from '../../shared';

const size = (bytes: number) => (bytes / 1048576).toFixed(2) + ' MiB';

export function PerformanceCard({ stage, cacheBytes, assetId, read }: {
  stage: React.RefObject<VoxletStageHandle | null>;
  cacheBytes: number;
  assetId: string;
  read: React.RefObject<(() => void) | null>;
}) {
  const { tr } = useI18n();
  const [open, setOpen] = useState(false);
  const [sample, setSample] = useState<VoxletStagePerformance | null>(null);
  useEffect(() => {
    if (!open) return;
    // Sample alongside the header, with no timer or WASM reads while collapsed.
    read.current = () => setSample(stage.current?.getPerformance() ?? null);
    read.current();
    return () => { read.current = null; };
  }, [stage, read, open, assetId]);

  return (
    <details className="vx-card" onToggle={event => setOpen(event.currentTarget.open)}>
      <summary style={{ ...cardTitleStyle, cursor: 'pointer' }}>{tr('Performance', '性能')}</summary>
      {open && <dl style={{ display: 'grid', gridTemplateColumns: '1fr auto', gap: 7, margin: '12px 0 0', fontSize: 12 }}>
        {[
          [tr('Frame rate', '帧率'), sample?.fps ? Math.round(sample.fps) + ' FPS' : '—'],
          [tr('Frame interval', '平均帧间隔'), sample?.frameIntervalMs ? sample.frameIntervalMs.toFixed(2) + ' ms' : '—'],
          [tr('Loaded surfels', '已加载表面粒子'), sample?.residentSurfels.toLocaleString() ?? '—'],
          [tr('Submitted surfels', '提交绘制粒子'), sample?.submittedSurfels?.toLocaleString() ?? '—'],
          [tr('Scene GPU estimate', '场景显存估算'), sample ? size(sample.estimatedGpuBytes) : '—'],
          [tr('Library cache', '素材缓存'), size(cacheBytes)],
        ].map(([label, value]) => <React.Fragment key={label}>
          <dt style={{ color: COLORS.textSecondary }}>{label}</dt>
          <dd style={{ textAlign: 'right', margin: 0, fontFamily: MONO }}>{value}</dd>
        </React.Fragment>)}
      </dl>}
    </details>
  );
}
