import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Clapperboard } from 'lucide-react';
import type {
  VoxletInspectionMeta as Meta, VoxletSessionReplacement, VoxletStoryboardSequence as Board,
} from '@voxlet/web';
import {
  cardTitleStyle, COLORS, IconClose, IconDownload, IconPlay, IconStop, triggerDownload, useI18n,
} from '../../../shared';
import { problemText } from '../../../shared/problem';
import { loadStudioWasm } from '../../../shared/studioWasm';
import { frameSize } from '../sequence';
import type { SessionSource, useStudioProjects } from '../useStudioProjects';
import {
  exportSessionFrames, newSessionDocument, openSessionDocument, recut, sessionBoard,
  sessionFile, sessionInputs, undoSession, type SessionDocument,
} from './document';
import { InputEditor } from './InputEditor';
import { adoptSession } from './pairing';
import { useSessionStage } from './useSessionStage';
import './session.css';

type Props = {
  controls: ReturnType<typeof useStudioProjects>;
  meta: Meta | null;
  board: Board;
  change: (board: Board) => void;
};

export function SessionPanel({ begin, ...props }: Props & { begin: () => void }) {
  const { tr } = useI18n();
  const [open, show] = useState(false);
  const { controls } = props;
  return <section className="vx-card vx-color-row">
    <Clapperboard aria-hidden size={14} color={COLORS.accent} />
    <span style={{ ...cardTitleStyle, flex: 1 }}>{tr('Interactive take', '互动记录')}</span>
    <button type="button" className="vx-btn" disabled={!!controls.busy}
      onClick={() => { begin(); show(true); }}>
      {controls.session ? tr('Continue editing', '继续改剪') : tr('Record or open', '录制或打开')}
    </button>
    {open && createPortal(<SessionDialog {...props} close={() => show(false)} />, document.body)}
  </section>;
}

function SessionDialog({ controls, board, meta, change, close }: Props & { close: () => void }) {
  const { tr, lang } = useI18n();
  const { session: doc, pendingSession: pending, setPendingSession: setPending, stage } = controls;
  const dialog = useRef<HTMLDialogElement>(null);
  const file = useRef<HTMLInputElement>(null);
  const task = useRef<AbortController | null>(null);
  const [busy, setBusy] = useState('');
  const [message, report] = useState('');
  const [capture, record] = useState<{
    source: SessionSource; title: string; size: ReturnType<typeof frameSize>; resumeAt: number;
  }>();
  const [seq, select] = useState(0);
  const [revision, refresh] = useState(0);
  const [original, compare] = useState(false);
  const selected = useMemo(() => doc && original ? { ...doc, cut: doc.original } : doc, [doc, original]);
  const source = controls.sessionSource();
  const format = useMemo(() => ({ ...board, fps: 30 }), [board]);
  const size = frameSize(format.aspect);
  const view = useSessionStage(capture ? undefined : selected, capture?.source.bytes, capture?.size ?? size);
  const info = useMemo(() => selected && sessionInputs(selected.cut), [selected]);
  const active = info?.inputs.find(row => row.seq === seq) ?? info?.inputs[0];
  const convert = useMemo(() => selected && sessionBoard(
    selected.cut, board, meta?.actors?.map(a => a.id) ?? [],
  ), [selected, board, meta]);
  const duration = capture ? 60_000 : info?.durationMs ?? 0;

  useEffect(() => {
    const node = dialog.current!;
    const owner = stage.current;
    node.showModal();
    owner?.setRenderLoopPaused(true);
    return () => {
      task.current?.abort();
      node.close();
      owner?.setRenderLoopPaused(false);
    };
  }, [stage]);

  function cancel() {
    task.current?.abort();
    task.current = null;
    setBusy('');
  }
  function requestClose() {
    if (capture && view.ready) {
      view.play(false);
      report(tr('Finish or discard the recording before closing.', '请完成或放弃录制后再关闭。'));
      return;
    }
    cancel();
    close();
  }
  async function run(label: string, work: (signal: AbortSignal) => Promise<void>) {
    cancel();
    view.play(false);
    const controller = new AbortController();
    task.current = controller;
    setBusy(label);
    report('');
    try { await work(controller.signal); }
    catch (error) { if (!controller.signal.aborted) report(problemText(error, lang)); }
    finally { if (task.current === controller) { task.current = null; setBusy(''); } }
  }
  function adopt(next?: SessionDocument, origin?: SessionSource) {
    if (!adoptSession(controls, next, origin)) return false;
    compare(false);
    refresh(n => n + 1);
    return true;
  }
  function open(files: File[]) {
    if (!files.length) return;
    void run(tr('Checking source…', '正在核对场景…'), async signal => {
      // A scene alone repairs the pending pair. A new history can reuse the
      // current take's verified bytes even after the main scene changes.
      const existing = files.some(file => /\.json$/i.test(file.name)) ? doc : pending ?? doc;
      const next = await openSessionDocument(await loadStudioWasm(), files, existing, source?.bytes, signal);
      signal.throwIfAborted();
      if (doc?.bytes && next.original === doc.original) {
        report(tr('The scene already matches this recording.', '当前记录已配对此场景。'));
        return;
      }
      if (!adopt(next, source)) return;
      view.setPosition(0);
      select(0);
    });
  }
  function discard() {
    if (!capture) return;
    view.setPosition(capture.resumeAt);
    record(undefined);
    report('');
  }
  function finish() {
    if (!capture) return;
    try {
      const take = view.finish();
      const next = take && { ...newSessionDocument(capture.title, take), bytes: capture.source.bytes };
      if (!adopt(next, capture.source)) return;
      record(undefined);
      select(0);
      view.setPosition(0);
      report(tr('Recording ready. Save the JSON with its source file.', '录制完成，请将记录和场景文件配对保存。'));
    } catch (error) {
      discard();
      report(problemText(error, lang));
    }
  }
  function edit(input: VoxletSessionReplacement) {
    if (!doc || !active) return;
    void run(tr('Replaying changes…', '正在重算后续操作…'), async signal => {
      const next = await recut(await loadStudioWasm(), doc, active.seq, input, signal);
      signal.throwIfAborted();
      adopt(next);
      report(tr('Updated the copy. The original is unchanged.', '副本已更新，原件仍可回放。'));
    });
  }
  function convertCues() {
    const next = convert?.copy;
    if (!next || !selected) return;
    void run(tr('Checking cues…', '正在核对分镜…'), async signal => {
      await controls.validateSessionBoard(selected, next, signal);
      signal.throwIfAborted();
      change(next);
      close();
    });
  }
  function frames() {
    if (!selected) return;
    void run(tr('Preparing frames…', '正在准备序列…'), async signal => {
      const { blob, review } = await exportSessionFrames(await loadStudioWasm(), selected, format, signal,
        (n, total) => { if (!signal.aborted) setBusy('PNG · ' + n + ' / ' + total); });
      signal.throwIfAborted();
      triggerDownload(blob, selected.title + '.session.frames.zip');
      const count = review.review_empty.length;
      report(count ? tr(count + ' empty frames to check', count + ' 帧全透明，请复查')
        : tr('PNG sequence exported', '已导出 PNG 序列'));
    });
  }
  const missing = pending ?? (!doc?.bytes ? doc : undefined);
  const paired = selected?.source;
  const disabled = !!busy || !!capture;
  const canExport = !!selected?.bytes && Number.isInteger(duration) && duration > 0 && duration <= 60_000;
  return <dialog ref={dialog} className="vx-color-dialog vx-session" aria-labelledby="vx-session-title"
    onCancel={e => { e.preventDefault(); if (busy) cancel(); else requestClose(); }}>
    <header className="vx-color-row">
      <strong id="vx-session-title">{tr('Interactive take', '互动记录')}</strong>
      <span>{capture ? tr('Recording', '录制中') + ' · ' + capture.title : selected?.title ?? controls.title}</span>
      <input hidden multiple type="file" ref={file} accept=".json,.vxc" onChange={e => {
        open(Array.from(e.target.files ?? [])); e.target.value = '';
      }} />
      <button className="vx-btn" type="button" disabled={disabled} onClick={() => file.current?.click()}>
        {tr('Open files', '打开文件')}</button>
      <button className="vx-btn" type="button" aria-label={tr('Close', '关闭')} onClick={requestClose}><IconClose size={14} /></button>
    </header>
    <div className="vx-session-grid">
      <div className="vx-color-left">
        <div className="vx-session-screen" data-recording={!!capture}>
          <div ref={view.surface} onClick={event => {
            if (!capture || !view.ready) return;
            const hit = view.tap(event.clientX, event.clientY);
            if (!hit) return;
            report('actorId' in hit ? hit.actorId + ' · ' + hit.part + (hit.kind === 'frame'
              ? ' · ' + tr('Frame ', '画帧 ') + hit.frame : ' · ' + tr('Spring', '回落'))
              : hit.kind === 'miss' ? tr('No hit', '未点中') : tr('No editable layer here', '此处没有可编辑的图层'));
          }} />
          {!view.ready && <small>{view.error ? <button type="button" className="vx-btn" onClick={view.retry}>
            {capture ? tr('Restart recording from zero', '从零重新录制') : tr('Retry preview', '重试预览')}</button> : capture || doc?.bytes
            ? tr('Opening the independent stage…', '正在打开独立舞台…')
            : tr('Record the loaded scene or open a recording with its .vxc.', '录制当前场景，或打开记录及其对应的 .vxc。')}</small>}
        </div>
        <div className="vx-color-row vx-session-clock">
          <button className="vx-btn" type="button" disabled={!view.ready || !!busy || !duration || (!!capture && view.position >= duration)}
            aria-label={view.playing ? tr('Pause', '暂停') : tr('Play', '播放')} onClick={() => {
              if (!view.playing && view.position >= duration) view.seek(0);
              view.play(!view.playing);
            }}>{view.playing ? <IconStop size={12} /> : <IconPlay size={12} />}</button>
          <input type="range" min={0} max={duration} step={1} value={view.position}
            disabled={disabled || !view.ready} aria-label={tr('Position (ms)', '位置（毫秒）')}
            onChange={e => { view.play(false); view.seek(Number(e.target.value)); }} />
          <output>{(view.position / 1000).toFixed(3)} / {(duration / 1000).toFixed(3)} s</output>
        </div>
      </div>
      <div className="vx-session-edit">
        {capture ? <>
          <strong>{tr('Click a visible part', '点按可见部件')}</strong>
          <p>{tr('Cycle a drawing or give a single-frame joint a small bounce. Empty clicks are ignored.',
            '多帧部件切到下一张图，单帧部件轻微摆动后回落。点空不触发操作。')}</p>
          <div className="vx-color-row">
            <button type="button" className="vx-btn" onClick={discard}>
              {tr('Discard', '放弃录制')}</button>
            <button type="button" className="vx-btn vx-btn-primary" disabled={!view.ready || !view.position}
              onClick={finish}>{tr('Finish recording', '完成录制')}</button>
          </div>
        </> : <>
          <button className="vx-btn" type="button" disabled={!source || disabled}
            onClick={() => {
              if (!source) return;
              report('');
              record({ source, title: controls.title.trim() || source.label, size, resumeAt: view.position });
            }}>
            {tr('Record loaded scene from zero', '从零录制当前场景')}{source && ' · ' + source.label}</button>
          {missing && <div className="vx-color-warning" role="alert">
            {tr('Recording retained. Open the matching .vxc.', '记录已保留，请打开配对的 .vxc。')} {missing.title} · {missing.problem}
            {pending && <button className="vx-btn" type="button" disabled={disabled} onClick={() => setPending(undefined)}>
              {tr('Return to current take', '返回当前记录')}</button>}
          </div>}
          {!doc && !pending && <p>{tr('Select a .session.json with its original .vxc. A recording contains confirmed inputs, not your scene files.',
            '可同时选择 .session.json 和原始 .vxc。记录只保存已确认的操作，需配对场景才能重开。')}</p>}
          {doc && <>
            {paired && <small>{paired.notice} {paired.localOnly && tr(
              'This scene is limited to local copies.', '此场景只支持在本机另存副本。')}</small>}
            <div className="vx-color-row">
              <strong>{original || doc.cut === doc.original ? tr('Original', '原件') : tr('Edited copy', '修改副本')}</strong>
              {doc.cut !== doc.original && <button type="button" className="vx-btn" disabled={disabled}
                onClick={() => compare(!original)}>{original ? tr('Show copy', '查看副本') : tr('Show original', '查看原件')}</button>}
              {doc.undo && <button type="button" className="vx-btn" disabled={disabled} onClick={() => adopt(undoSession(doc))}>
                {tr('Undo edit', '撤销改剪')}</button>}
            </div>
            {active && <select className="vx-input" aria-label={tr('Recorded input', '录制操作')} disabled={disabled}
              value={active.seq} onChange={e => {
                const next = info?.inputs.find(row => row.seq === Number(e.target.value));
                if (next) { view.play(false); select(next.seq); view.seek(next.time); }
              }}>{info?.inputs.map(row => <option key={row.seq} value={row.seq}>
                {(row.time / 1000).toFixed(3)} s · {row.label}
              </option>)}</select>}
            {active && <InputEditor key={[active.seq, revision, original].join('/')} initial={active.change}
              locked={disabled || original || !doc.bytes} apply={edit} />}
            {convert && <details>
              <summary>{tr('Storyboard', '分镜')} · {convert.copy?.events.length ?? 0} {tr('usable', '可转换')} · {convert.issues.length} {tr('omitted', '无法转换')}</summary>
              {convert.issues.map((issue, i) => <p key={i}>{issue.timeMs} ms · {issue.reason}</p>)}
              {convert.copy && <button type="button" className="vx-btn" disabled={disabled || !source || !doc.bytes}
                onClick={convertCues}>{tr('Replace cues with compatible events', '用可转换的事件替换分镜')}</button>}
            </details>}
          </>}
        </>}
      </div>
    </div>
    <footer className="vx-color-row">
      <span role="status">{busy || view.error || message || tr('Independent stage · 30 fps output', '独立舞台 · 每秒输出 30 帧')}</span>
      {busy ? <button className="vx-btn" type="button" onClick={cancel}>{tr('Cancel', '取消')}</button> :
        !capture && selected && <>
          {paired && <button className="vx-btn" type="button" disabled={paired.localOnly} onClick={() => {
            if (paired.localOnly || paired.bytes !== selected.bytes) return;
            const { buffer, byteOffset, byteLength } = paired.bytes;
            const data = buffer instanceof ArrayBuffer ? new Uint8Array(buffer, byteOffset, byteLength) : paired.bytes.slice();
            const blob = new Blob([data], { type: 'application/octet-stream' });
            triggerDownload(blob, selected.title + '.vxc');
          }}><IconDownload size={12} />{tr('Save scene', '保存场景')} .vxc</button>}
          <button className="vx-btn" type="button" onClick={() => {
            const suffix = selected.cut === selected.original ? '.session.json' : '.cut.session.json';
            triggerDownload(sessionFile(selected.cut), selected.title + suffix);
          }}><IconDownload size={12} />{tr('Save recording', '保存记录')}</button>
          <button className="vx-btn vx-btn-primary" type="button" disabled={!canExport} onClick={frames}>
            <IconDownload size={12} />{tr('PNG frames', '导出 PNG 序列')}</button>
        </>}
    </footer>
  </dialog>;
}
