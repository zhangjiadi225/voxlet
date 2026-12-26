import type { VoxletInspectionMeta, VoxletPoseResult } from '@voxlet/web';
import { BORDER, COLORS, SegmentedControl, useI18n } from '../../shared';

const failures = {
  noScene: ['No scene loaded', '尚未载入场景'],
  unknownActor: ['Actor not found', '找不到所选角色'],
  noSample: ['No evaluated pose yet', '尚未得到姿态样本'],
  noActiveClip: ['No active clip', '当前没有可采样动作'],
  unknownSurface: ['Surface not bound to this actor', '所选表面未绑定到此角色'],
  invalidBinding: ['Invalid surface binding', '表面绑定无效'],
  unsupported: ['Pose inspection requires a newer engine', '请升级引擎以查看姿态'],
  staleSample: ['Waiting for a matching sample', '正在等待与当前选择匹配的样本'],
  invalidResponse: ['Invalid pose data', '姿态数据格式无效'],
} as const;

function xyz(point: number[]): string {
  return point.map((n) => n.toFixed(2)).join(', ');
}

export function ActorPosePanel({
  meta,
  pose,
  scope,
  onScope,
  requestedTimeMs,
  onSetParam, compare, onCompare, comparison,
}: {
  meta: VoxletInspectionMeta | null;
  pose: VoxletPoseResult | null;
  scope: string | null;
  onScope: (next: string | null) => void;
  requestedTimeMs?: number | null;
  onSetParam: (name: string, value?: number) => void;
  compare: boolean;
  onCompare: (enabled: boolean) => void;
  comparison: VoxletPoseResult | null;
}) {
  const { tr } = useI18n();
  const surfaces = meta?.surfaces ?? [];
  const failure = pose && !pose.ok ? failures[pose.reason] ?? failures.invalidResponse
    : !meta?.actorId ? failures.unknownActor
    : !meta.clips.length ? failures.noActiveClip
    : failures.noSample;
  return (
    <div
      style={{
        borderLeft: BORDER, padding: '7px 10px', display: 'flex', flexDirection: 'column',
        minHeight: 0, gap: 5, color: COLORS.textSecondary, fontSize: 10.5,
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 5 }}>
        <SegmentedControl<'summary' | 'pose'>
          size="xs"
          ariaLabel={tr('Actor inspection', '角色检视')}
          value={scope === null ? 'summary' : 'pose'}
          onChange={(view) => onScope(view === 'summary' ? null : '')}
          options={[
            { value: 'summary', label: tr('Geometry', '静态几何') },
            { value: 'pose', label: tr('Pose', '当前姿态') },
          ]}
        />
        {scope !== null && surfaces.length > 1 && (
          <select
            aria-label={tr('Inspect surface', '检视表面')}
            className="vx-input"
            value={scope}
            onChange={(event) => onScope(event.currentTarget.value)}
            style={{ minWidth: 0, maxWidth: 155, fontSize: 11, height: 24 }}
          >
            <option value="">{tr('All surfaces', '全部表面')}</option>
            {surfaces.map((surface) => <option key={surface.id} value={surface.id}>{surface.id}</option>)}
          </select>
        )}
      </div>
      <div className="vx-num" style={{ minHeight: 0, flex: 1, overflowY: 'auto', overscrollBehavior: 'contain', lineHeight: 1.65, overflowWrap: 'anywhere' }}>
        {scope === null ? (
          <>
            <div>{tr('Scene · stored points', '场景去重存储点数')} {meta?.uniquePointCount?.toLocaleString() ?? '—'}</div>
            <div>{tr('Scene · instance points', '场景实例总点数')} {meta?.instancePointCount?.toLocaleString() ?? '—'}</div>
            {surfaces.length === 0 && (
              <div>{meta?.surfaces ? tr('No bound surfaces', '当前角色没有绑定表面') : tr('No surface data', '无表面数据')}</div>
            )}
            {surfaces.map((surface) => (
              <div key={surface.id} style={{ borderTop: BORDER, paddingTop: 3 }}>
                <span style={{ color: COLORS.textPrimary }}>{surface.id}</span>
                {' · '}{surface.pointCount.toLocaleString()} {tr('points', '点')}
                <div>
                  {surface.skinned
                    ? `${surface.jointCount} ${tr('joints', '个蒙皮关节')}`
                    : surface.rootBoneId ?? tr('Rigid', '刚性')}
                  {' · '}{surface.lodTiers} {tr('LOD tiers', '级细节')}
                  {' · '}{tr('VRAM', '显存')} {(surface.vramBytes / 1024).toFixed(1)} KB
                </div>
              </div>
            ))}
            <div>{tr('Bundle', '包体积')} {meta?.sceneStats ? `${(meta.sceneStats.bundleBytes / 1024).toFixed(1)} KB` : '—'}</div>
          </>
        ) : !pose?.ok ? (
          tr(failure[0], failure[1])
        ) : (
          <>
            <div style={{ color: COLORS.textPrimary }}>
              {Math.round(pose.sampledTimeMs)} ms
              {requestedTimeMs != null && Math.round(requestedTimeMs) !== Math.round(pose.sampledTimeMs)
                ? ` (${tr('req', '请求')} ${Math.round(requestedTimeMs)} ms)`
                : ''}
              {' · '}{tr('Transformed points', '变换后点数')} {pose.transformedPointCount.toLocaleString()}
            </div>
            {pose.resolvedParams && pose.resolvedParams.length > 0 && (
              <div style={{ borderTop: BORDER, paddingTop: 4, marginTop: 4 }}>
                <div style={{ color: COLORS.textPrimary }}>
                  {tr('Parameters', '参数')} {pose.paramVersion !== undefined ? `(v${pose.paramVersion})` : ''}
                </div>
                {pose.resolvedParams.map((p) => (
                  <div key={p.id} style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                    <span style={{flex:1,minWidth:0}}>{p.id} · {p.value.toFixed(2)} {p.source === 'host_override'
                      ? tr('override', '覆盖') : p.source === 'action_track' ? tr('track', '动作轨') : tr('default', '默认')}</span>
                    {p.allow_host !== false && (
                      <input type="number" className="vx-input" key={p.source}
                        aria-label={tr('Override ', '覆盖参数 ') + p.id}
                        style={{ width: 64, height: 22, padding: 2, fontSize: 11 }}
                        min={p.min} max={p.max} step="any" placeholder={String(+p.value.toFixed(3))}
                        onBlur={e => {
                          const input = e.currentTarget;
                          if (!input.value) return;
                          if (!input.reportValidity()) return;
                          onSetParam(p.id, input.valueAsNumber);
                          input.value = '';
                        }}
                        onKeyDown={e => { if (e.key === 'Enter') e.currentTarget.blur(); }}
                      />
                    )}
                    {p.source === 'host_override' && (
                      <button
                        type="button"
                        className="vx-btn"
                        style={{ padding: '0 4px', fontSize: 9.5 }}
                        onClick={() => onSetParam(p.id)}
                      >
                        {tr('Clear', '清除')}
                      </button>
                    )}
                  </div>
                ))}
              </div>
            )}
            {pose.paramDiagnostics && pose.paramDiagnostics.length > 0 && (
              <div style={{ color: COLORS.amber }}>
                {tr('Param diagnostics', '参数诊断')}: {pose.paramDiagnostics.map((d) => `${d.param}:${d.reason}`).join(', ')}
              </div>
            )}
            {pose.viewDiagnostics && pose.viewDiagnostics.length > 0 && (
              <div style={{ borderTop: BORDER, paddingTop: 4, marginTop: 4 }}>
                <div style={{ color: COLORS.textPrimary }}>{tr('View drivers', '视角驱动')}</div>
                {pose.viewDiagnostics.map((d) => (
                  <div key={d.driver_id}>
                    {d.driver_id} ({d.reference_bone}): {d.azimuth_deg !== null ? `${d.azimuth_deg.toFixed(1)}°` : '—'}
                    {d.neighbors ? ` [${d.neighbors[0].toFixed(0)}°, ${d.neighbors[1].toFixed(0)}°] w=${(d.blend_weight ?? 0).toFixed(2)}` : ''}
                    {d.coverage.kind === 'uncovered' ? ` · ${tr('Uncovered', '未覆盖')}: ${d.coverage.reason}` : ''}
                  </div>
                ))}
              </div>
            )}
            {pose.variantClip && (
              <div>
                {tr('Direction variant', '方向变体')}: {pose.variantClip} ({pose.variantBasis ?? ''})
              </div>
            )}
            {pose.hiddenBones && pose.hiddenBones.length > 0 && (
              <div>
                {tr('Hidden bones', '隐藏部件')}: {pose.hiddenBones.join(', ')}
              </div>
            )}
            {pose.scope === 'view' ? (
              <div>
                <label>
                  <input type="checkbox" checked={compare} onChange={e => onCompare(e.target.checked)} />
                  {tr('Compare camera +45°', '对比镜头 +45°')}
                </label>
                {compare && (comparison?.ok ? <>
                  <div>+45° · {Math.round(comparison.sampledTimeMs)} ms</div>
                  {comparison.viewDiagnostics?.map(d => <div key={d.driver_id}>
                    {d.driver_id} · {d.azimuth_deg?.toFixed(1) ?? '—'}° · [{d.neighbors?.join(', ')}] w={d.blend_weight?.toFixed(2) ?? '—'}
                  </div>)}
                </> : tr('No matching comparison', '暂无同帧对照'))}
              </div>
            ) : <div>{tr('View inspection unavailable', '当前引擎不支持视角检视')}</div>}
            <div>
              {pose.meanDisplacement === null || pose.previousTimeMs === null
                ? tr('No comparable sample', '无可比样本')
                : `${tr('Mean sample displacement', '抽样平均位移')} ${pose.meanDisplacement.toFixed(3)} · ${tr('from', '上次')} ${Math.round(pose.previousTimeMs)} ms`}
            </div>
            {pose.bounds && <div>{tr('World bounds', '世界包围盒')} [{xyz(pose.bounds[0])}] – [{xyz(pose.bounds[1])}]</div>}
            {pose.bones.length > 0 && (
              <details>
                <summary>{tr('Bones · actor / world', '骨骼 · 角色局部 / 世界坐标')} ({pose.bones.length})</summary>
                {pose.bones.map((bone) => <div key={bone.id}>{bone.id} [{xyz(bone.local)}] / [{xyz(bone.world)}]</div>)}
              </details>
            )}
            {pose.sockets.map((socket) => (
              <div key={socket.id}>{tr('Socket · world', '挂点 · 世界坐标')} {socket.id} [{xyz(socket.world)}]</div>
            ))}
            {pose.ik.map((chain) => (
              <div key={chain.id}>{tr('IK end', '逆向运动学末端')} {chain.id} [{xyz(chain.end)}]</div>
            ))}
            {pose.samples.length > 0 && (
              <details>
                <summary>{tr('Sampled points · world', '抽样点 · 世界坐标')} ({pose.samples.length})</summary>
                {pose.samples.map((point) => (
                  <div key={`${point.surfaceId}:${point.index}`}>{point.surfaceId} #{point.index} [{xyz(point.world)}]</div>
                ))}
              </details>
            )}
          </>
        )}
      </div>
    </div>
  );
}
