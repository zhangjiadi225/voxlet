import React, { useCallback, useEffect, useRef, useState } from 'react';
import type { VoxletInspectionMeta, VoxletStageHandle } from '@voxlet/web';
import type { StudioAsset } from '../../../registries';
import { COLORS, useI18n } from '../../../shared';
import { CalibrationDrafts } from './CalibrationDrafts';
import { CalibrationPanel } from './CalibrationPanel';
import { cameraOf, compileControls, compileProject, listRevisions, openLocalProject, restoreProject, saveProject, type Project } from './project';
import { solveSimilarityFit } from './math';
import { captureTake, renderTake } from './playback';
import type { CalibrationViewEntry, CalibrationPoint2D } from './types';

interface Options {
  stage: React.RefObject<VoxletStageHandle | null>;
  asset: StudioAsset;
  meta: VoxletInspectionMeta | null;
  select: (asset: StudioAsset) => void;
  pause: () => void;
  sync: () => void;
  selection: React.RefObject<number>;
  active: boolean;
  editing: boolean;
}

export function useCalibration({ stage, asset, meta, select, pause, sync, selection, active, editing }: Options) {
  const { tr } = useI18n();
  const [projects, setProjects] = useState<Record<string, Project>>({});
  const [versions, setVersions] = useState<number[]>([]);
  const [version, setVersion] = useState(0);
  const [message, setMessage] = useState('');
  const [loading, setLoading] = useState(false);
  const operation = useRef(0);
  const urls = useRef(new Set<string>());
  const project = projects[asset.id];
  const owns = useCallback((id: string) => Object.hasOwn(projects, id), [projects]);
  const view = project?.views.find(v => v.viewId === project.viewId);
  const ready = Boolean(view && meta?.actorId === project?.source.entity_id);
  const initial = useRef('');
  const bundles = useRef(new Map<string, { live: Uint8Array; control: Uint8Array }>());
  const replay = useRef<ReturnType<typeof captureTake> | null>(null);
  const resetPreview = useRef<(() => void) | null>(null);
  const own = (url?: string | null) => { if (url) urls.current.add(url); };
  useEffect(() => () => { for (const url of urls.current) URL.revokeObjectURL(url); }, []);
  useEffect(() => {
    if (active) void listRevisions().then(setVersions).catch(error => setMessage(String(error)));
  }, [active]);

  const update = (patch: Partial<Project>) => setProjects(prev => ({
    ...prev, [asset.id]: { ...prev[asset.id], ...patch },
  }));
  const edit = (id: string, patch: Partial<CalibrationViewEntry>) => {
    const invalidate = 'anchors' in patch || 'reference' in patch || 'camera' in patch || 'locked' in patch;
    update({
      views: project.views.map(v => v.viewId === id ? { ...v, ...patch } : v),
      ...(invalidate ? { draft: undefined } : {}),
    });
  };
  const move = (id: string, canvasPx: CalibrationPoint2D) => {
    if (!view || view.locked || view.role === 'holdout') return;
    const validation = view.anchors.some(a => a.id === id && a.role === 'validation');
    edit(view.viewId, {
      anchors: view.anchors.map(a => a.id === id ? { ...a, canvasPx } : a),
      measured: [...new Set([...(view.measured ?? []), id])],
      fit: validation ? view.fit : null,
    });
  };
  const picker = useRef<HTMLInputElement>(null);
  const open = async (input: number | File[]) => {
    const start = ++selection.current;
    const request = ++operation.current;
    setLoading(true);
    setMessage(tr('Loading calibration…', '加载校准工程…'));
    try {
      const p = await (typeof input === 'number' ? restoreProject(input) : openLocalProject(input));
      p.views.forEach(v => own(v.reference?.previewUrl));
      const built = await compileProject(p);
      const control = await compileControls(p.source);
      if (request !== operation.current || start !== selection.current) {
        setMessage('');
        return;
      }
      bundles.current.set(built.id, { live: built.bundleBytes!, control });
      if (p.clip !== 'turn_live') built.bundleBytes = control;
      replay.current = null;
      setProjects(prev => ({ ...prev, [built.id]: p }));
      initial.current = '';
      select(built);
      setMessage('');
    } catch (error) {
      if (request === operation.current) setMessage(String(error));
    } finally {
      if (request === operation.current) setLoading(false);
    }
  };
  const jump = (next: CalibrationViewEntry, clip = project.clip) => {
    if (!stage.current || !ready) return;
    try {
      resetPreview.current?.();
      pause();
      const snapshot = { ...project, viewId: next.viewId, clip };
      const pair = bundles.current.get(asset.id);
      const bytes = clip === 'turn_live' ? pair?.live : pair?.control;
      if (bytes && bytes !== asset.bundleBytes) {
        update({ viewId: next.viewId, clip });
        initial.current = '';
        select({ ...asset, bundleBytes: bytes });
        return;
      }
      const take = replay.current;
      replay.current = null;
      // An angle button always moves to its own frozen camera and animation.
      // Only explicit take playback may restore a different camera or override.
      renderTake(stage.current, snapshot, take?.clip === clip ? take : {
        clip, timeMs: next.timeMs, camera: cameraOf(next), overrides: {}, variant: null,
        lodBias: 1, parallaxStrength: 0, secondaryMotion: false,
      });
      update({ viewId: next.viewId, clip });
      sync();
      setMessage('');
    } catch (error) { setMessage(String(error)); }
  };
  useEffect(() => {
    // The loaded bundle decides when a pose needs restoring. Changing the
    // inspector tab only toggles the overlay, never the actor or its inputs.
    if (!ready || !view) { initial.current = ''; return; }
    const key = asset.id + ':' + meta?.loadGeneration;
    if (initial.current !== key) {
      initial.current = key;
      jump(view);
    }
  }, [asset.id, meta?.loadGeneration, ready, view]);
  const save = async () => {
    try {
      const saved = await saveProject(project);
      setVersions(await listRevisions());
      setVersion(saved.version);
      setMessage(tr('Saved locally · ', '已保存至本机 · ') + saved.id);
    } catch (error) { setMessage(String(error)); }
  };
  const fit = (id: string) => {
    if (!view || view.locked || !stage.current) return;
    try {
      const solved = solveSimilarityFit(view.role, view.anchors);
      if (!solved.fit) return;
      const input = captureTake(stage.current, project.source.entity_id);
      if (input.clip !== project.clip || input.timeMs !== view.timeMs || Object.keys(input.overrides).length) {
        throw Error(tr('Reselect the angle before fitting', '请重新选择校准角后再拟合'));
      }
      const c = input.camera;
      const camera = { ...view.camera, target: c.target, orthoHeight: c.ortho_height_voxels,
        yawDeg: c.yaw_rad * 180 / Math.PI, pitchDeg: c.pitch_rad * 180 / Math.PI };
      edit(id, { fit: solved.fit, camera });
      setMessage('');
    } catch (error) { setMessage(String(error)); }
  };
  const record = () => {
    if (!stage.current) return;
    try {
      resetPreview.current?.();
      const take = { ...captureTake(stage.current, project.source.entity_id), calibrationViewId: project.viewId };
      const takes = project.takes.filter(t => t.clip !== take.clip || t.timeMs !== take.timeMs);
      update({ takes: [...takes, take].sort((a,b) => a.timeMs - b.timeMs), clip: take.clip });
      setMessage(tr('Recorded camera and parameters · ', '已记录镜头和参数 · ') + take.timeMs + ' ms');
    } catch (error) { setMessage(String(error)); }
  };
  const panel = (
    <div style={{ display: 'grid', gap: 8, fontSize: 11 }}>
      <section className="vx-card" style={{ display: 'grid', gap: 6 }}>
        <input ref={picker} type="file" multiple hidden accept=".json,image/png,image/jpeg,image/webp"
          aria-label={tr('Calibration files', '校准文件')} onChange={event => {
            const files = Array.from(event.currentTarget.files ?? []);
            event.currentTarget.value = '';
            if (files.length) void open(files);
          }} />
        <button type="button" className="vx-btn vx-btn-primary" disabled={loading} onClick={() => picker.current?.click()}>
          {tr('Open local calibration', '打开本地校准工程')}
        </button>
        {!project && <span>{tr('Select calibration.json, the entity source and its images together. Files stay local.',
          '同时选择 calibration.json、角色源文件和原画。文件仅在本机读取。')}</span>}
        <div style={{ display: 'flex', gap: 5 }}>
          <button className="vx-btn" disabled={!ready || loading} onClick={save}>
            {tr('Save locally', '保存工程')}
          </button>
          {versions.length > 0 && <>
            <select className="vx-input" style={{ flex: 1, minWidth: 0 }} value={version || versions[0]}
              aria-label={tr('Saved revisions', '本地修订')} onChange={e => setVersion(Number(e.target.value))}>
              {versions.map(n => <option key={n} value={n}>#{n}</option>)}
            </select>
            <button className="vx-btn" disabled={loading} onClick={() => open(version || versions[0])}>
              {tr('Reopen', '重开')}
            </button>
          </>}
        </div>
        {message && <div role="status" style={{ color: COLORS.amber, overflowWrap: 'anywhere' }}>{message}</div>}
        {ready && view && <>
          <div style={{ display: 'flex', gap: 4 }}>
            {['turn_raw', 'turn_helper_control', 'turn_live'].map((id, i) =>
              <button key={id} className="vx-pill" data-active={project.clip === id}
                onClick={() => jump(view, id)}>
                {[tr('Raw','原动作'), tr('Baked','辅助骨'), tr('Live','实时')][i]}
              </button>)}
          </div>
          <button className="vx-btn" onClick={record}>{tr('Record pose inputs', '记录当前时刻、参数与镜头')}</button>
          {project.takes.length > 0 && <div style={{ display: 'flex', gap: 3, flexWrap: 'wrap' }}>
            {project.takes.map(t => <button key={t.clip + t.timeMs} className="vx-pill" onClick={() => {
              if (!stage.current) return;
              replay.current = t;
              jump(project.views.find(v => v.viewId === t.calibrationViewId) ?? view, t.clip);
            }}>{t.clip} · {Math.round(t.timeMs)} ms</button>)}
            <button className="vx-pill" onClick={() => update({ takes: [] })}>{tr('Clear inputs', '清除记录')}</button>
          </div>}
        </>}
      </section>
      {ready && view && <CalibrationPanel key={[asset.id,meta?.loadGeneration,view.viewId].join(':')}
        views={project.views} activeViewId={view.viewId}
        onSelectView={id => jump(project.views.find(v => v.viewId === id)!)}
        onUpdateView={edit}
        onFitView={fit}
        onToggleLock={id => {
          if (!view.locked) jump(view);
          edit(id, { locked: !view.locked });
        }}
        onRelinkReference={(id, image) => {
          own(image.previewUrl);
          const old = view.reference;
          if (old && image.contentId === old.contentId) {
            edit(id, { reference: { ...old, previewUrl: image.previewUrl, blob: image.blob, missing: false } });
            return;
          }
          const crop = old?.crop;
          const anchors = view.anchors.map(a => ({ ...a, imagePx: {
            x: (a.imagePx.x - (crop?.x ?? 0)) * image.naturalWidth / (crop?.width || image.naturalWidth),
            y: (a.imagePx.y - (crop?.y ?? 0)) * image.naturalHeight / (crop?.height || image.naturalHeight),
          } }));
          edit(id, { reference: image, locked: false, fit: null, framing: undefined, measured: [], anchors });
        }}
      />}
      {active && editing && ready && view && stage.current && <CalibrationDrafts
        key={[asset.id,meta?.loadGeneration,view.viewId,view.locked,project.clip].join(':')}
        resetPreview={resetPreview}
        project={project} view={view} stage={stage.current} onInspect={sync}
        onDraft={draft => update({ draft })} />}
    </div>
  );
  const selectClip = (id: string) => {
    if (view && ready) jump(view, id);
  };
  return { panel, project, owns, view, showOverlay: ready && active, move, selectClip, resetPreview };
}
