import React, { useEffect, useRef, useState } from 'react';
import type { VoxletInspectionMeta as Meta, VoxletStoryboardSequence as Board } from '@voxlet/web';
import { EFFECTS, EFFECT_TINTS, STUDIO_EXAMPLES, type StudioAsset, type StudioExample } from '../../registries';
import {
  cardTitleStyle, COLORS, IconClose, IconDownload, IconPlay, IconPlus, IconReset, IconSparkles,
  IconTrash, IconUpload, localizeAssetLabel, shortClipLabel, useI18n,
} from '../../shared';
import { ColorPanel } from './ColorPanel';
import { SessionPanel } from './session';
import { MotionPanel } from '../motion';
import { canExportTrack, frameSize } from './sequence';
import { effectDefaults, supportsRoles } from './templates';
import type { useStudioProjects } from './useStudioProjects';

const row: React.CSSProperties = { display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 };
const card: React.CSSProperties = { display: 'grid', gap: 8, flexShrink: 0, minWidth: 0, fontSize: 11 };
const fill: React.CSSProperties = { flex: 1, minWidth: 0, fontSize: 11 };
const muted: React.CSSProperties = { fontSize: 11, color: COLORS.textSecondary, lineHeight: 1.45 };
const truncate: React.CSSProperties = { ...fill, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' };

type Props = {
  controls: ReturnType<typeof useStudioProjects>;
  asset: StudioAsset;
  assets: StudioAsset[];
  meta: Meta | null;
  board: Board;
  clip?: string;
  fit: (value: boolean) => void;
  change: (board: Board, undo?: boolean) => void;
  beginSession: () => void;
  undo?: Board;
  select: (asset: StudioAsset) => void;
  inspectActor: (actor: string) => void;
};

export function ProjectStatus({ controls }: Pick<Props, 'controls'>) {
  const { busy, message } = controls;
  const { tr } = useI18n();
  if (!busy && !message) return null;
  return <div style={{ ...row, ...muted, padding: '6px 12px 0' }} role="status">
    <span style={{ ...fill, overflowWrap: 'anywhere', maxHeight: 64, overflowY: 'auto' }}>{busy || message}</span>
    {busy
      ? <button className="vx-btn" type="button" onClick={controls.cancel}>{tr('Cancel', '取消')}</button>
      : <button className="vx-btn" type="button" aria-label={tr('Dismiss message', '关闭提示')}
          onClick={controls.dismiss}><IconClose size={11} /></button>}
  </div>;
}

export function ProjectPanel({ controls, asset, assets, meta, board, clip, change, undo, fit, select, inspectActor, beginSession }: Props) {
  const { tr, lang } = useI18n();
  const { works, busy, preview } = controls;
  const file = useRef<HTMLInputElement>(null);
  const effectFile = useRef<HTMLInputElement>(null);
  const importCues = useRef(false);
  const [options, setOptions] = useState(() => effectDefaults(board, asset.id));
  useEffect(() => {
    if (EFFECTS.some(item => item.id === board.id)) setOptions(effectDefaults(board, asset.id));
  }, [board.id, asset.id]);
  const { effect, color, duration, target } = options;
  const [requestedTime, setTime] = useState(0);
  const insert = Math.min(requestedTime, board.duration_ms);
  const setInsert = (time: number) => setTime(Math.min(board.duration_ms, Math.max(0, Math.round(time))));
  const [reuseMode, setReuseMode] = useState('replace');
  const firstTarget = board.events.find(c => c.event.kind === 'cross_form_morph')?.event;
  const destination = firstTarget?.kind === 'cross_form_morph' ? firstTarget.target_bundle_path : undefined;
  useEffect(() => {
    if (destination) setOptions(prev => ({ ...prev, target: destination }));
  }, [destination]);
  const [burst, setBurst] = useState(0);
  const [start, setStart] = useState(0);
  const [end, setEnd] = useState<number>();
  const until = Math.min(board.duration_ms, end ?? board.duration_ms);
  const targets = assets.filter(a => a.id !== asset.id && (a.bundleBytes || a.bundleUrl) && !a.hasLiveLayers);
  const to = targets.find(a => a.id === target) ?? targets.find(a => a.id === 'shanhai-jiuwei') ?? targets[0];
  const canDress = !!meta?.sockets?.length && supportsRoles(meta);
  const availableEffects = EFFECTS.filter(e => e.id !== 'roles' || canDress || e.id === effect);
  const layered = meta?.actors?.some(a => a.layerCanvas);
  const disabled = !!busy || !meta;
  const noMorph = effect === 'evolve' && (layered || !to);
  const size = frameSize(board.aspect);
  const bursts = board.events.flatMap(({ time_ms, event }, index) =>
    event.kind === 'spawn_particle_burst' ? [{ index, time_ms }] : []);
  const activeBurst = bursts.find(b => b.index === burst) ?? bursts[0];
  const currentClip = meta?.clips.find(c => c.id === clip);

  const position = !board.events.length || reuseMode === 'replace' ? undefined
    : reuseMode === 'append' ? board.duration_ms : insert;
  const original = STUDIO_EXAMPLES.find(spec => spec.subject === asset.id);
  const reuse = (input: File | string | StudioExample) => controls.reuse(input, next => {
    setOptions(effectDefaults(next, asset.id));
    change(next);
  }, position);
  const chooseFile = (cuesOnly: boolean) => {
    importCues.current = cuesOnly;
    file.current?.click();
  };
  const runPreset = (mode: 'play' | 'apply' | 'insert') => {
    if (!meta) return;
    void controls.make({ effect, duration, color, target: to?.id }, copy => {
      if (mode === 'play') void preview.play(copy);
      else change(copy);
    }, mode === 'insert' ? insert : undefined);
  };

  return <>
    {controls.calibration && <div style={muted}>{tr(
      'Save this project in Calibrate. Open another asset or project to edit cues.',
      '请在「校准」保存此工程。打开其他素材或工程即可编辑分镜。')}</div>}

    {!controls.calibration && <SessionPanel controls={controls} meta={meta} board={board} change={change} begin={beginSession} />}
    {!controls.calibration && <MotionPanel controls={controls} drawing={asset.drawing} />}
    {!controls.calibration && <ColorPanel controls={controls} asset={asset} assets={assets}
      meta={meta} select={select} inspectActor={inspectActor} />}

    <section className="vx-card" style={card}>
      <div style={row}><IconSparkles size={13} color={COLORS.accent} />
        <span style={cardTitleStyle}>{tr('Effects', '效果案例')}</span>
        <span style={{ ...truncate, ...muted, textAlign: 'right' }}>{localizeAssetLabel(asset, lang)}</span>
      </div>
      <select aria-label={tr('Effect', '效果')} className="vx-input" style={{ width: '100%' }} value={effect}
        onChange={e => {
          const next = EFFECTS.find(x => x.id === e.target.value)!;
          setOptions({ ...options, effect: next.id, color: next.color, duration: next.duration });
        }}>
        {availableEffects.map(e => <option key={e.id} value={e.id}>{tr(e.en, e.zh)}</option>)}
      </select>
      {effect === 'roles' && !canDress ? <p style={muted}>{tr(
        'This preset needs compatible head, hand and back accessories and three actions.',
        '这个预设需要可匹配的头部、手部和背部配件，以及对应的三个动作。'
      )}</p> : <>
        {noMorph && <div style={muted}>{layered
          ? tr('Morphs need a flat sprite or a 3D subject. Layers can still use particles.', '变形需要平面精灵或三维素材。分层素材可使用粒子效果。')
          : tr('Import another asset to morph into.', '请先导入另一份素材作为变形目标。')}</div>}
        {effect === 'evolve' && !noMorph && <label style={row}>{tr('Into', '变成')}
          <select aria-label={tr('Target asset', '目标素材')} className="vx-input" style={fill} value={to?.id ?? ''}
            onChange={e => setOptions({ ...options, target: e.target.value })}>
            {targets.map(a => <option key={a.id} value={a.id}>{localizeAssetLabel(a, lang)}</option>)}
          </select>
        </label>}
        <div style={row}>
          <div role="group" aria-label={tr('Tint', '主色')} style={{ ...row, flex: 1, gap: 4 }}>
            {EFFECT_TINTS.map(swatch => (
              <button key={swatch.color} type="button" aria-label={tr(swatch.en, swatch.zh)}
                title={tr(swatch.en, swatch.zh)} aria-pressed={swatch.color === color}
                onClick={() => setOptions({ ...options, color: swatch.color })}
                style={{ width: 20, height: 20, padding: 0, background: swatch.color, borderRadius: 10,
                  border: '2px solid ' + COLORS.bgCard, cursor: 'pointer',
                  boxShadow: color === swatch.color ? '0 0 0 1px ' + COLORS.textPrimary : undefined }} />
            ))}
            <input type="color" value={color} style={{ width: 29, height: 24, cursor: 'pointer' }}
              aria-label={tr('Custom tint', '自定义主色')} title={tr('Custom tint', '自定义主色')}
              onInput={e => setOptions({ ...options, color: e.currentTarget.value })} />
          </div>
          <label style={row} title={tr('Effect duration', '效果时长')}>
            <input type="number" className="vx-input vx-num" aria-label={tr('Effect duration', '效果时长')} value={duration} min={effect === 'reform' ? 2800 : 500} max={10000} step={100}
              style={{ width: 64 }} onChange={e => setOptions({ ...options, duration: Number(e.target.value) })} /> ms
          </label>
        </div>
        <div style={row}>
          {preview.playing
            ? <button className="vx-btn vx-btn-danger" style={fill} type="button" onClick={preview.stop}>{tr('Stop', '停止')}</button>
            : <button className="vx-btn" style={fill} type="button" disabled={disabled || !!noMorph} onClick={() => runPreset('play')}>
                <IconPlay size={11} />{tr('Try effect', '预览案例')}</button>}
          <button className="vx-btn vx-btn-primary" style={fill} type="button" disabled={disabled || !!noMorph}
            onClick={() => runPreset('apply')}>{board.events.length ? tr('Replace cues', '替换分镜') : tr('Apply', '套用到分镜')}</button>
        </div>
        {board.events.length > 0 && <div style={row}>
          <label style={{ ...row, flex: 1 }}>{tr('At', '在')}
            <input type="number" className="vx-input vx-num" value={insert} min={0} max={board.duration_ms}
              step={50} style={{ width: 66 }} onChange={e => setInsert(+e.target.value)} />
            ms
          </label>
          <button type="button" className="vx-btn" disabled={disabled || !!noMorph} onClick={() => runPreset('insert')}>
            <IconPlus size={11} />{tr('Insert', '插入效果')}</button>
        </div>}
      </>}
    </section>

    <section className="vx-card" style={card}>
      <div style={row}>
        <span style={{ ...cardTitleStyle, flex: 1 }}>{tr('Storyboard', '当前分镜')}</span>
        <span className="vx-num" style={muted}>{board.events.length} {tr('cues', '条')} · {board.duration_ms} ms</span>
        {undo && <button className="vx-btn" type="button" title={tr('Undo cue change', '撤销分镜修改')}
          onClick={() => { change(undo, true); setOptions(effectDefaults(undo, asset.id)); }}><IconReset size={12} /></button>}
      </div>
      <div style={row}>
        <select aria-label={tr('Frame shape', '画面比例')} className="vx-input" style={fill} value={board.aspect}
          onChange={e => change({ ...board, aspect: e.target.value as Board['aspect'] })}>
          <option value="square1x1">1 ∶ 1</option><option value="portrait9x16">9 ∶ 16</option>
          <option value="landscape16x9">16 ∶ 9</option>
          {board.aspect === 'custom' && <option value="custom">{tr('Custom', '自定义')}</option>}
        </select>
        <select aria-label={tr('Frame rate', '帧率')} className="vx-input" style={fill} value={board.fps}
          onChange={e => change({ ...board, fps: Number(e.target.value) })}>
          {[...new Set([12, 20, 24, 25, 30, 50, 60, board.fps])].map(f => <option key={f} value={f}>{f} fps</option>)}
        </select>
      </div>
      <label style={{ ...row, ...muted }}>
        <input type="checkbox" checked={controls.fitFrame} onChange={e => fit(e.target.checked)} />
        {tr('Leave room for motion', '为动作和粒子留白')}
      </label>
      {board.events.length > 0 && <button type="button" className="vx-btn"
        disabled={disabled} onClick={() => preview.playing ? preview.stop() : preview.play(board)}>
        <IconPlay size={11} />{preview.playing ? tr('Stop preview', '停止预览') : tr('Play storyboard', '播放当前分镜')}
      </button>}
      {currentClip && meta && <button className="vx-btn" type="button" disabled={disabled} onClick={() => change({
        ...board, id: 'clip', title: currentClip.id, duration_ms: currentClip.durationMs * (currentClip.loopMode === 'PingPong' ? 2 : 1),
        events: [{ time_ms: 0, event: { kind: 'play_clip', actor_id: meta.actorId, clip_id: currentClip.id } }],
      })}>{tr('Use clip only', '仅用当前动作')} · {shortClipLabel(currentClip.id, lang)}</button>}
      <button className="vx-btn" type="button" disabled={disabled} onClick={() => controls.frames()}>
        <IconDownload size={12} />{tr('PNG sequence', '透明序列')} · {size.width} × {size.height}
      </button>
      {canExportTrack(board) && (bursts.length !== 1 || board.events.some(e => e.event.kind === 'set_particle_emitter')) &&
        <button type="button" className="vx-btn" disabled={disabled} onClick={() => controls.frames('track')}>
          <IconDownload size={12} />{tr('Particle track only', '单独导出整段粒子')}
        </button>}
      {activeBurst && <div style={row}>
        {bursts.length > 1 && <select className="vx-input" style={fill} aria-label={tr('Burst cue', '火花事件')}
          value={activeBurst.index} onChange={e => setBurst(+e.target.value)}>
          {bursts.map(b => <option key={b.index} value={b.index}>#{b.index + 1} · {b.time_ms} ms</option>)}
        </select>}
        <button type="button" className="vx-btn" style={fill} disabled={disabled}
          onClick={() => controls.frames(activeBurst.index)}><IconDownload size={12} />{tr('Burst only', '单独导出火花')}</button>
      </div>}
      {(bursts.length > 0 || board.events.some(c => c.event.kind === 'set_particle_emitter' && c.event.enabled)) &&
        <details style={muted}>
          <summary style={{ cursor: 'pointer', color: COLORS.textPrimary }}>{tr('Extract editable particles', '提取可编辑粒子效果')}</summary>
          <div style={{ ...row, margin: '8px 0' }}>
            <input type="number" className="vx-input vx-num" style={fill} min={0} max={board.duration_ms - 1}
              aria-label={tr('Effect start (ms)', '提取起点（毫秒）')} value={start} onChange={e => setStart(+e.target.value)} />
            <span>–</span>
            <input type="number" className="vx-input vx-num" style={fill} min={1} max={board.duration_ms}
              aria-label={tr('Effect end (ms)', '提取终点（毫秒）')} value={until} onChange={e => setEnd(+e.target.value)} />
            <span>ms</span>
            <button type="button" className="vx-btn" disabled={disabled} onClick={() => controls.extract(start, until)}>
              <IconDownload size={12} />{tr('Effect JSON', '下载效果')}</button>
          </div>
          {tr('Includes bursts and emitter settings in one shot. No artwork or particles born before the start.',
            '提取同一镜头的瞬发和持续发射设置，不含素材和起点前已飞出的粒子。')}
        </details>}
    </section>

    <section className="vx-card" style={card}>
      <span style={cardTitleStyle}>{tr('Projects', '作品')}</span>
      {asset.localOnly && <div style={muted}>{tr(
        'This example is limited to local copies.', '此示例只支持在本机另存副本。')}</div>}
      <input className="vx-input" aria-label={tr('Project name', '作品名')} value={controls.title}
        style={{ width: '100%' }} placeholder={asset.label} onChange={e => controls.setTitle(e.target.value)} />
      <div style={row}>
        <button type="button" className="vx-btn vx-btn-primary" disabled={disabled} style={fill}
          onClick={() => controls.save(false)}>{tr('Save copy', '另存副本')}</button>
        <button type="button" className="vx-btn" disabled={disabled || asset.localOnly} style={fill} onClick={() => controls.save(true)}>
          <IconDownload size={12} />{tr('Project', '下载工程')}</button>
      </div>
      <input hidden type="file" accept=".zip" ref={file} onChange={e => {
        const selected = e.target.files?.[0];
        e.target.value = '';
        if (!selected) return;
        if (importCues.current) void reuse(selected);
        else void controls.reopen(selected);
      }} />
      <div style={row}>
        <button type="button" className="vx-btn" style={fill} disabled={!!busy} onClick={() => chooseFile(false)}>
          <IconUpload size={12} />{tr('Open ZIP', '打开工程包')}</button>
        <button type="button" className="vx-btn" style={fill} disabled={disabled} onClick={() => chooseFile(true)}>
          <IconSparkles size={12} />{tr('Use ZIP cues', '套用包内分镜')}</button>
      </div>
      <input hidden type="file" accept=".effect.json,.json" ref={effectFile} onChange={e => {
        const selected = e.target.files?.[0];
        e.target.value = '';
        if (selected) void reuse(selected);
      }} />
      <button type="button" className="vx-btn" disabled={disabled} onClick={() => effectFile.current?.click()}>
        <IconSparkles size={12} />{tr('Use particle effect · JSON', '套用粒子效果 · JSON')}
      </button>
      {!!board.events.length && <div style={row}>
        <label style={row}>{tr('Reuse cues', '套用方式')}
          <select className="vx-input" value={reuseMode} onChange={e => setReuseMode(e.target.value)}>
            <option value="replace">{tr('Replace', '替换分镜')}</option>
            <option value="append">{tr('Append', '接在末尾')}</option>
            <option value="insert">{tr('Layer at', '按时间叠加')}</option>
          </select>
        </label>
        {reuseMode === 'insert' && <label style={row}>
          <input type="number" aria-label={tr('Reuse at (ms)', '叠加时刻（毫秒）')} className="vx-input vx-num"
            value={position} min={0} max={board.duration_ms} step={1} style={{ width: 60 }}
            onChange={e => setInsert(+e.target.value)} />
          ms
        </label>}
      </div>}
      <div style={muted}>{position == null
        ? tr('Reuse replaces the storyboard and keeps your subject.', '套用分镜时保留角色与造型，替换当前分镜。')
        : tr(`Keep the current cues and add the new ones at ${position} ms.`,
          `保留已有分镜，从 ${position} 毫秒起套用新分镜。`)}</div>
      {original && <div style={row}>
        <button type="button" className="vx-btn" style={fill} disabled={!!busy}
          onClick={() => controls.openOriginal(original)}>{tr('Open original storyboard', '打开原作分镜')}</button>
        <button type="button" className="vx-btn" disabled={disabled} onClick={() => reuse(original)}
          title={tr('Use original particles', '套用原作粒子')}><IconSparkles size={12} /></button>
      </div>}
      <div style={muted}>{tr('In this browser', '此浏览器中')} · {works.length}</div>
      {works.map(work => <div key={work.id} style={row}>
        <button type="button" aria-label={tr('Open ', '打开') + work.title} title={new Date(work.created).toLocaleString()} style={{ ...fill, justifyContent: 'flex-start' }}
          className="vx-btn" disabled={!!busy} onClick={() => controls.reopen(work.id)}>
          <span style={truncate}>{work.title}</span>
          <span className="vx-num" style={{ fontSize: 10 }}>{new Date(work.created).toLocaleTimeString()}</span>
        </button>
        <button type="button" className="vx-btn" disabled={disabled} aria-label={tr('Reuse cues from ', '套用分镜 · ') + work.title}
          title={tr('Reuse cues', '套用分镜')} onClick={() => reuse(work.id)}><IconSparkles size={12} /></button>
        <button type="button" className="vx-btn" disabled={!!busy} aria-label={tr('Delete ', '删除') + work.title}
          onClick={() => controls.remove(work)}><IconTrash size={11} /></button>
      </div>)}
    </section>
  </>;
}
