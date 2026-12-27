import { useImperativeHandle, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { authorEntity, type VoxletEntitySource, type VoxletStageHandle } from '@voxlet/web';
import { COLORS, Slider, useI18n } from '../../../shared';
import { loadStudioWasm } from '../../../shared/studioWasm';
import { helperCandidate, helperKey, helperRotation, morphCandidate } from './drafts';
import { calibrationId, type Project } from './project';
import type { CalibrationViewEntry } from './types';

interface Props {
  stage: VoxletStageHandle;
  project: Project;
  view: CalibrationViewEntry;
  resetPreview: RefObject<(() => void) | null>;
  onDraft: (draft: Project['draft']) => void;
  onInspect: () => void;
}

export function CalibrationDrafts({ stage, project, view, resetPreview, onDraft, onInspect }: Props) {
  const { tr } = useI18n();
  const [angle, setAngle] = useState(0);
  const [part, setPart] = useState('jaw');
  const [patch, setPatch] = useState('lips');
  const [selected, setSelected] = useState<string[]>([]);
  const [name, setName] = useState('');
  const [delta, setDelta] = useState<[number,number,number]>([0,0,0.1]);
  const [param, setParam] = useState('');
  const [message, setMessage] = useState('');
  const sequence = useRef(0);
  const source = project.source;
  const surface = source.representations.solid;
  const helper = Object.entries(source.schema_version === 4 ? source.drivers ?? {} : {})
    .find(([,d]) => d.scope === 'view_relative' && d.target.kind === 'bone_trs' && (d.rep == null || d.rep === 'solid'));
  const bone = helper?.[1].target.part;
  const actor_id = source.entity_id;
  const restore = useRef<(() => void) | null>(null);
  const clearPreview = () => {
    sequence.current++;
    restore.current?.();
    restore.current = null;
  };
  const reset = () => {
    clearPreview();
    setAngle(0);
  };
  useImperativeHandle(resetPreview, () => reset);
  useLayoutEffect(() => clearPreview, []);
  if (source.schema_version !== 4 || surface.kind !== 'surface' || !helper ||
      !view.locked || view.role !== 'fit' || !view.reference?.previewUrl || project.clip !== 'turn_live') return null;
  const key = helperKey(source, helper[0], view.yawDeg);
  const capabilities = stage.getRuntimeCapabilities();
  const patches = surface.nodes[part]?.patches ?? {};
  const shape = patches[patch]?.shape;
  const pointIds = shape?.kind === 'points' ? Object.keys(shape.points) : [];
  const save = async (make: () => VoxletEntitySource) => {
    const request = ++sequence.current;
    try {
      const sample = stage.getPlaybackTelemetry();
      const meta = stage.getInspectionMeta();
      if (!meta?.camera || sample?.actorId !== actor_id || sample.resolvedClipId !== project.clip ||
          Math.round(sample.sampledTimeMs ?? -1) !== view.timeMs) throw Error('Return to the selected angle first');
      const pose = stage.getActorPoseForView(actor_id, '', {
        ...meta.camera, view_id: view.viewId, camera_version: 1,
      });
      const yaw = pose.ok ? pose.viewDiagnostics?.find(d => d.driver_id === helper[0])?.azimuth_deg : null;
      if (yaw == null || Math.abs(yaw - view.yawDeg) > 0.1) throw Error('Camera and angle must match the calibration');
      const candidate = make();
      const calibration = await calibrationId(project);
      const module = await loadStudioWasm();
      if (request !== sequence.current) return;
      // Compile without replacing the active scene. No trial automatically becomes a source change.
      authorEntity(module, { op: 'build', source: candidate, rep: 'solid' });
      onDraft({ source: candidate, viewId: view.viewId, calibration });
      setMessage(tr('Draft compiled. Save the project to retain it.', '草稿已编译，保存工程后可恢复。'));
    } catch (error) { if (request === sequence.current) setMessage(String(error)); }
  };
  return <section className="vx-card" style={{display:'grid',gap:7,minWidth:0}}>
    {key && <>
      <strong>{tr('Helper bone','辅助骨')} · {bone} · Δ {angle}°</strong>
      <Slider min={-30} max={30} step={1} value={angle}
        ariaLabel={tr('Preview local rotation','试调局部旋转')}
        onChange={next => {
          if (!next) {
            reset();
            onInspect();
            return;
          }
          const meta = stage.getInspectionMeta();
          if (meta?.actorId !== actor_id) return;
          sequence.current++;
          const target = { cmd: 'setViewRotationPreview' as const, actor_id, driver_id: helper[0], input_deg: view.yawDeg };
          stage.sendPacket({ ...target, rotation_quat: helperRotation(key.rotation_quat, next) });
          restore.current = () => {
            const current = stage.getInspectionMeta();
            if (current?.actorId !== actor_id || current.loadGeneration !== meta.loadGeneration) return;
            stage.sendPacket({ ...target, rotation_quat: null });
            stage.stepDeterministic(0);
          };
          setAngle(next);
          stage.stepDeterministic(0);
          onInspect();
        }} />
      <button className="vx-btn" disabled={!angle || !capabilities.viewPoseReadback}
        onClick={() => save(() => helperCandidate(project, view, helper[0], angle))}>
        {tr('Save angle draft','保存此角修正草稿')}
      </button>
    </>}
    {!capabilities.sparseMorph || !capabilities.viewPoseReadback
      ? <span>{tr('Sparse shape inspection unavailable','当前端不支持稀疏形变检视')}</span>
      : <details>
        <summary>{tr('Named point selection','命名点选区')}</summary>
        <div style={{display:'grid',gap:5,marginTop:6}}>
          <select className="vx-input" aria-label={tr('Part','部件')} value={part} onChange={e => {
            const id = e.target.value;
            setPart(id); setPatch(Object.keys(surface.nodes[id].patches ?? {})[0] ?? ''); setSelected([]);
          }}>{Object.keys(surface.nodes).map(id => <option key={id}>{id}</option>)}</select>
          <select className="vx-input" aria-label={tr('Patch','面片')} value={patch}
            onChange={e => { setPatch(e.target.value); setSelected([]); }}>
            {Object.keys(patches).map(id => <option key={id}>{id}</option>)}
          </select>
          <select className="vx-input" multiple size={4} style={{height:72}}
            aria-label={tr('Points','点')} value={selected}
            onChange={e => setSelected(Array.from(e.target.selectedOptions, o => o.value))}>
            {pointIds.map(id => <option key={id}>{id}</option>)}
          </select>
          <div style={{display:'flex', gap:4}}>{delta.map((n,i) => <label key={i} style={{minWidth:0}}>
            Δ{'XYZ'[i]}<input type="number" className="vx-input" style={{width:'100%'}} step={0.05}
              value={n} onChange={e => {
                const next: typeof delta = [...delta];
                next[i] = Number(e.target.value);
                setDelta(next);
              }} />
          </label>)}</div>
          <input className="vx-input" value={name} onChange={e => setName(e.target.value)}
            placeholder={tr('New target name','新形状名称')} />
          <select className="vx-input" aria-label={tr('Bind to','绑定至')} value={param} onChange={e => setParam(e.target.value)}>
            <option value="">{tr('Current angle','当前校准角')} · {view.yawDeg}°</option>
            {Object.keys(source.params ?? {}).map(id => <option key={id}>{id}</option>)}
          </select>
          <button className="vx-btn" disabled={!name.trim() || !selected.length}
            onClick={() => {
              reset();
              void save(() => morphCandidate(project, view, {name:name.trim(), part, patch, points:selected, delta, parameter:param}));
            }}>
            {tr('Save shape draft','保存形变候选')} · {selected.length}
          </button>
        </div>
      </details>}
    {message && <span role="status" style={{color:COLORS.amber, overflowWrap:'anywhere'}}>{message}</span>}
    {project.draft?.viewId === view.viewId && <div style={{display:'flex', gap:4}}>
      <button className="vx-btn" onClick={() => {
        const url = URL.createObjectURL(new Blob([JSON.stringify(project.draft)],{type:'application/json'}));
        const a = document.createElement('a');
        a.href=url; a.download=actor_id + '-draft.json'; a.click();
        setTimeout(() => URL.revokeObjectURL(url), 1500);
      }}>{tr('Download draft','下载草稿')}</button>
      <button className="vx-btn" onClick={() => {reset();onDraft(undefined);setMessage('');}}>{tr('Discard','丢弃')}</button>
    </div>}
  </section>;
}
