import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Spline } from 'lucide-react';
import { VoxletStage, type VoxletEntitySource, type VoxletJointTrack, type VoxletStageHandle } from '@voxlet/web';
import { loadMotionExample } from '../../registries';
import { cardTitleStyle, COLORS, IconClose, IconDownload, IconUpload, triggerDownload, useI18n } from '../../shared';
import { problemText } from '../../shared/problem';
import { loadStudioWasm } from '../../shared/studioWasm';
import type { Drawing } from '../../shared/drawing';
import { timelineSeek } from '../../playback';
import { CurveEditor } from '../inspector/CurveEditor';
import { timingCurve } from '../inspector/curves';
import { studyProject } from '../projects/examples';
import type { StudioProject } from '../projects/sources';
import type { useStudioProjects } from '../projects/useStudioProjects';
import { runSourceJob } from '../recolor';
import { arc, changeTrack, channels, motionCast, motionInput, retime, type Channel } from './tracks';
import './motion.css';

type Input = { sources: Record<string, VoxletEntitySource>; cast?: Drawing['cast']; part?: string; segment?: number };

export function MotionPanel({ controls, drawing }: {
  controls: Pick<ReturnType<typeof useStudioProjects>, 'openCopy' | 'report' | 'busy'>;
  drawing?: Drawing;
}) {
  const { tr, lang } = useI18n();
  const [input, setInput] = useState<Input>();
  const current = useMemo(() => motionInput(drawing), [drawing]);
  const file = useRef<HTMLInputElement>(null);
  const open = async (chosen?: File) => {
    try {
      const data: Input = chosen ? { sources: { base: JSON.parse(await chosen.text()) } } : await loadMotionExample();
      if (!channels(data.sources.base, data.cast?.assets.base.rep).length) {
        controls.report(tr('Choose a v5 source with an unlocked surface or live layer track.',
          '请选择含有可编辑立体或实时图层轨道的 v5 源稿。'));
        return;
      }
      setInput(data);
    } catch (e) { controls.report(problemText(e, lang)); }
  };
  return <section className="vx-card vx-color-panel">
    <div className="vx-color-row"><Spline size={14} color={COLORS.accent} />
      <span style={cardTitleStyle}>{tr('Motion curves', '运动曲线')}</span>
      <input type="file" ref={file} accept=".json" hidden onChange={e => {
        const selected = e.target.files?.[0];
        e.target.value = '';
        if (selected) void open(selected);
      }} />
      <button type="button" className="vx-btn" style={{ marginLeft: 'auto' }} disabled={!!controls.busy}
        onClick={() => file.current?.click()}><IconUpload size={12} />entity.json</button>
    </div>
    {current && <button type="button" className="vx-btn vx-btn-primary" disabled={!!controls.busy}
      onClick={() => setInput(current)}>{tr('Edit current motion in a copy', '用副本调整当前动作')}</button>}
    <button type="button" className="vx-btn" disabled={!!controls.busy}
      onClick={() => void open()}>{tr('Try the easel path', '试调画架入场轨迹')}</button>
    {input && createPortal(<MotionEditor input={input} close={() => setInput(undefined)} openCopy={controls.openCopy}/>, document.body)}
  </section>;
}

function MotionEditor({ input, close, openCopy }: {
  input: Input; close: () => void; openCopy: (project: StudioProject) => void;
}) {
  const { tr, lang } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
  const stage = useRef<VoxletStageHandle>(null);
  const [source, setSource] = useState(input.sources.base);
  const list = useMemo(() => channels(source, input.cast?.assets.base.rep), [source, input]);
  const [selected, select] = useState<Channel>(() => list.find(c => c.part === input.part) ?? list[0]);
  const ch = list.find(c => c.part === selected.part && c.rep === selected.rep && c.clip === selected.clip)!;
  const [index, setIndex] = useState(input.segment ?? 1);
  const track = ch.track;
  const start = track.keys[index - 1].ms;
  const end = track.keys[index].ms;
  const duration = track.keys.at(-1)!.ms;
  const path = track.kind === 'trs' ? track.keys[index].path : undefined;
  const [error, setError] = useState('');
  const [rangeError, setRangeError] = useState('');
  const build = useMemo(() => ({ source, clip: ch.clip, rep: ch.rep }), [source, ch.clip, ch.rep]);
  const [preview, setPreview] = useState<{ build: typeof build; copy: StudioProject }>();
  const copy = preview?.copy;
  const [loaded, setLoaded] = useState<Uint8Array>();
  const [playing, play] = useState(false);
  const [time, setTime] = useState(input.segment ? Math.round((start + end) / 2) : start);
  const ready = !!copy && preview.build === build && loaded === copy.primary.bytes && !error;

  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);

  useEffect(() => {
    const { source, rep, clip } = build;
    const task = new AbortController();
    const { signal } = task;
    setError('');
    setRangeError('');
    play(false);
    const timer = setTimeout(async () => {
      try {
        const cast: Drawing['cast'] = input.cast ? motionCast(input.cast, clip, source !== input.sources.base) : {
          id: source.entity_id, assets: { base: { directory: 'base', rep } },
          actors: { subject: { asset: 'base', action: clip } },
        };
        const result = await runSourceJob({ op: 'study', cast, sources: { ...input.sources, base: source } }, signal);
        const mod = await loadStudioWasm();
        signal.throwIfAborted();
        if (result.kind !== 'study') throw Error('No preview');
        setPreview({ build, copy: studyProject(mod, cast, source.display_name ?? source.entity_id, source.license, result) });
      } catch (e) { if (!signal.aborted) setError(problemText(e, lang)); }
    }, 300);
    return () => { clearTimeout(timer); task.abort(); };
  }, [build, input, lang]);

  useEffect(() => {
    if (!playing || !ready) return;
    let id: number;
    const tick = () => {
      const sample = stage.current?.getPlaybackTelemetry()?.sampledTimeMs;
      if (sample != null) setTime(Math.round(sample));
      id = requestAnimationFrame(tick);
    };
    id = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(id);
  }, [playing, ready]);

  const seek = (ms: number, resume = false) => {
    setTime(ms);
    play(resume);
    const handle = stage.current;
    const meta = handle?.getInspectionMeta();
    if (!handle || !meta || preview?.build !== build) return;
    handle.sendPackets([{ cmd: 'setPaused', paused: true }, timelineSeek(meta, ch.clip, ms)]);
    handle.stepDeterministic(0);
    if (resume) handle.sendPacket({ cmd: 'setPaused', paused: false });
  };
  const edit = (apply: (draft: VoxletJointTrack) => void) => {
    setTime(Math.round((start + end) / 2));
    setSource(changeTrack(source, ch, apply));
  };
  const pathControls = path?.controls;
  const downloadSource = () => triggerDownload(new Blob([JSON.stringify(source, null, 2)], { type: 'application/json' }), 'entity.json');

  return <dialog ref={dialog} className="vx-color-dialog vx-motion-dialog" aria-labelledby="motion-title"
    onCancel={e => { e.preventDefault(); close(); }}>
    <header className="vx-color-row">
      <strong id="motion-title">{tr('Motion curves', '运动曲线')}</strong><span>{source.display_name ?? source.entity_id}</span>
      <button type="button" className="vx-btn" aria-label={tr('Close', '关闭')} onClick={close}><IconClose size={14}/></button>
    </header>
    <div className="vx-motion-grid">
      <div className="vx-color-left">
        <div className="vx-color-canvas" aria-busy={!ready && !error}>
          {copy && <VoxletStage ref={stage} wasmModuleLoader={loadStudioWasm} bundleBytes={copy.primary.bytes}
            pixelUpscale={1} interactive={false} transparent paused={!playing} morphOnSwitch={false}
            onSourceLoaded={bytes => {
              if (bytes !== copy.primary.bytes || preview.build !== build) return;
              stage.current?.sendPacket({ cmd: 'setRenderStyle', ...copy.scene.style });
              setLoaded(bytes);
              seek(time);
            }} onError={setError} />}
          {!ready && !error && <small>{tr('Preparing preview…', '正在生成预览…')}</small>}
          {error && <span role="alert">{error}</span>}
        </div>
        <div className="vx-color-row">
          <button type="button" className="vx-btn" disabled={!ready}
            onClick={() => playing ? seek(Math.round(stage.current?.getPlaybackTelemetry()?.sampledTimeMs ?? time)) : seek(time, true)}>
            {playing ? tr('Pause', '暂停') : tr('Play', '播放')}</button>
          <input aria-label={tr('Preview time', '预览时间')} type="range" style={{ flex: 1 }} min={0} max={duration}
            disabled={!ready} value={time} onChange={e => seek(Number(e.target.value))} />
          <span className="vx-num">{time} ms</span>
        </div>
        <form key={ch.rep + ch.clip + ch.part} className="vx-motion-window" onSubmit={event => {
          event.preventDefault();
          const data = new FormData(event.currentTarget);
          const a = Number(data.get('from')), b = Number(data.get('to'));
          let valid = false;
          const next = changeTrack(source, ch, t => { valid = retime(t, a, b); });
          if (!valid) {
            setRangeError(tr('Choose a longer range with distinct key times.', '请拉长区间，避免关键帧重合。'));
            return;
          }
          setIndex(a > 0 ? 2 : 1);
          setTime(a);
          setSource(next);
          event.currentTarget.reset();
        }}>
          <span>{tr('Fit track into', '轨道时间范围')}</span>
          <input className="vx-input" type="number" aria-label={tr('Start (ms)', '起点（毫秒）')} name="from" min={0} max={duration} required defaultValue={0}/>
          <span>–</span>
          <input className="vx-input" type="number" aria-label={tr('End (ms)', '终点（毫秒）')} name="to" min={0} max={duration} required defaultValue={duration}/>
          <span>ms</span>
          <button className="vx-btn" type="submit">{tr('Retime', '重排时间')}</button>
        </form>
        {rangeError && <span role="alert">{rangeError}</span>}
      </div>
      <div className="vx-motion-edit">
        <label>{tr('Track', '轨道')}
          <select className="vx-input" value={list.indexOf(ch)} onChange={e => {
            const next = list[Number(e.target.value)];
            select(next); setIndex(1); setRangeError(''); seek(0);
          }}>{list.map((c, i) => <option value={i} key={i}>{c.rep} · {c.clip} · {c.part}</option>)}</select>
        </label>
        <label>{tr('Segment', '片段')}
          <select className="vx-input" value={index} onChange={e => {
            const i = Number(e.target.value);
            setIndex(i); seek(track.keys[i - 1].ms);
          }}>{track.keys.slice(1).map((k, i) =>
            <option key={i} value={i + 1}>{track.keys[i].ms} – {k.ms} ms</option>)}</select>
        </label>
        <CurveEditor compact bounded value={timingCurve(track.keys[index].ease)}
          playheadT={time > end ? -1 : (time - start) / (end - start)} onReplayMorph={() => { if (ready) seek(start, true); }}
          onChange={v => edit(t => {
            t.keys[index].ease = v.p1x === v.p1y && v.p2x === v.p2y ? undefined : [v.p1x, v.p1y, v.p2x, v.p2y];
          })} />
        {track.kind === 'trs' && <div className="vx-motion-path">
          <label><input type="checkbox" checked={!!path} onChange={e => edit(t => {
            if (t.kind === 'trs') t.keys[index].path = e.target.checked ? arc(t.keys[index - 1], t.keys[index]) : undefined;
          })}/>{tr('Spatial path', '空间路径')}</label>
          {pathControls && <>
            <label><input type="checkbox" checked={path.orient ?? false} onChange={e => edit(t => {
              if (t.kind === 'trs') t.keys[index].path!.orient = e.target.checked;
            })}/>{tr('Face tangent', '朝向切线')}</label>
            {pathControls.map((point, i) => <div key={i} className="vx-color-row">
              P{i + 1}{point.map((v, j) => <input type="number" step="any" className="vx-input" key={j}
                aria-label={'P' + (i + 1) + ' ' + 'XYZ'[j]} value={v} onChange={e => {
                  const value = e.target.valueAsNumber;
                  if (Number.isFinite(value)) edit(t => { if (t.kind === 'trs') t.keys[index].path!.controls[i][j] = value; });
                }}/>)}
            </div>)}
          </>}
        </div>}
      </div>
    </div>
    <footer className="vx-color-row">
      <button className="vx-btn" type="button" onClick={() => { setIndex(1); seek(0); setSource(input.sources.base); setRangeError(''); }}>
        {tr('Reset all', '全部重置')}</button>
      <span>{tr('Keep the JSON to edit the motion again.', '保留源稿可再次编辑动作。')}</span>
      <button className="vx-btn" type="button" disabled={!ready} onClick={downloadSource}><IconDownload size={12}/>{tr('Source', '源稿')}</button>
      <button className="vx-btn vx-btn-primary" type="button" disabled={!ready}
        onClick={() => { if (copy) { openCopy(copy); close(); } }}>{tr('Open a copy', '打开副本')}</button>
    </footer>
  </dialog>;
}
