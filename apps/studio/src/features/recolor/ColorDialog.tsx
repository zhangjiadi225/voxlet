import { useEffect, useMemo, useRef, useState } from 'react';
import { Palette } from 'lucide-react';
import { AIRMAIL } from '../../registries';
import {
  COLORS, IconClose, IconDownload, shortClipLabel, triggerDownload, useI18n,
} from '../../shared';
import type { SceneState } from '../../playback';
import type { Drawing } from '../../shared/drawing';
import './recolor.css';
import { actorSource, pixelLayers, type Candidate } from './drawing';
import { beatAt, colorHits, swatches, type Scope } from './colors';
import { ColorPreview } from './ColorPreview';
import { useDrawingEditor, useEditResult } from './useDrawingEditor';

interface Props {
  scene: SceneState;
  drawing: Drawing;
  cursorTime: number;
  original: Uint8Array;
  apply: (drawing: Drawing, bytes: Uint8Array, color: string) => Promise<void>;
  close: () => void;
}

const tints = ['#8e5aff', '#13bbef', '#29d9a9', '#ffce45', '#ff592d', '#ff5893'];

type Translate = ReturnType<typeof useI18n>['tr'];

function trialMessage(tr: Translate, sample: Omit<Candidate, 'drawing'>, before: boolean) {
  if (sample.failure) {
    const { key, message } = sample.failure;
    if (message === 'final pose differs from rest') {
      return key + tr(' · Last pose must match rest. Try a middle beat.',
        ' · 末拍应与静止姿态一致，请尝试中间拍点。');
    }
    return [tr('Checks blocked this edit', '未通过源稿检查'), key, message].filter(Boolean).join(' · ');
  }
  if (sample.review) return tr('This project requires visual review. Download the trial for the source project.',
    '此源稿需要人工复核，请下载试改文件并在原项目中复核。');
  if (before) return tr('Switch to After to confirm.', '切回「试改」查看结果后即可确认。');
  if (!sample.configured) return tr('No checks configured. Confirm by inspecting the preview.',
    '源稿未设置检查规则，请先核对画面。');
  return tr('A new look keeps the original in your library.', '另存为新造型，原稿保留在素材库中。');
}

export function ColorDialog({ scene, drawing, cursorTime, original, apply, close }: Props) {
  const { lang, tr } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);

  const { actor } = scene;
  const { source, revision, rep } = actorSource(drawing, actor);
  const layers = pixelLayers(source, rep);
  const actions = [...Object.keys(source.actions ?? {}), '__rest'];
  const courier = source.entity_id === AIRMAIL.artwork.source.entity_id;
  const [action, setAction] = useState(scene.clip ?? actions[0]);
  const [part, setPart] = useState(() => {
    const unlocked = layers.filter(l => !source.parts[l.part].locked?.includes('color'));
    const featured = courier && unlocked.find(l => l.part === AIRMAIL.part);
    return (featured || unlocked[0] || layers[0]).part;
  });
  const [scope, setScope] = useState<Scope>('action');
  const [playing, play] = useState(false);
  const [cursor, setCursor] = useState<number>();
  const [selection, setSelection] = useState<number[]>();
  const [origin, setOrigin] = useState('');
  const [custom, setTint] = useState<string>();
  const [ready, setReady] = useState<Uint8Array>();
  const [committing, setCommitting] = useState(false);
  const [rejected, setRejected] = useState('');

  const { request, failure } = useDrawingEditor(drawing, actor);
  const applying = committing && !failure;
  const query = useMemo(() => ({ op: 'colors', part, action } as const), [part, action]);
  const response = useEditResult(request, query);
  const info = response?.kind === 'colors' ? response.info : undefined;
  const locked = info?.locked.includes('color');
  const start = info && scene.clip === action ? beatAt(info, cursorTime) : 0;
  const palette = useMemo(() => info ? swatches(info, start) : [], [info, start]);
  const from = palette.includes(origin) ? origin : palette[0];
  const tint = custom ?? tints.find(t => t !== from?.slice(0, 7))!;
  const hits = useMemo(() => info ? colorHits(info, from) : [], [info, from]);
  const beat = cursor ?? start;
  const time = cursor == null && scene.clip === action ? cursorTime
    : info?.beats.find(b => b.beat === beat)?.time_ms ?? 0;
  const selected = scope === 'selection' && selection ? selection : [beat];
  const wanted = new Set(selected);
  const rows = hits.filter(b => b.pixels && (scope === 'action' || wanted.has(b.beat)));
  const pixels = rows.reduce((n, b) => n + b.pixels, 0);
  const beats = rows.map(b => b.beat).join(',');
  const to = '#' + tint.trim().toLowerCase().replace(/^#/, '');
  const valid = /^#[\da-f]{6}$/.test(to);

  const step = useMemo(() => !info || locked || !beats || !valid || to === from?.slice(0, 7)
    ? undefined : { op: 'preview' as const, from, to, beats: beats.split(',').map(Number) },
  [info, locked, beats, valid, from, to]);
  const trial = useEditResult(request, step);
  const sample = trial?.kind === 'preview' ? trial.sample : undefined;
  const error = failure || rejected || (response?.kind === 'error' && response[lang]) ||
    (trial?.kind === 'error' && trial[lang]);
  const waiting = !error && (!info || (!!step && !trial));
  const canApply = !error && sample?.eligible && !sample.review && ready === sample.bytes;
  const message = error || (applying ? tr('Creating a new look…', '正在生成新造型…')
    : waiting ? tr('Checking visible pixels…', '正在检查可见像素…')
    : locked ? tr('Color is locked for this part.', '源稿已锁定这个部件的颜色。')
    : !palette.length ? tr('No visible paint in this action.', '这个动作里没有可见颜色。')
    : !pixels ? tr('Select a beat with a match.', '请选择命中原色的拍点。')
    : !valid ? tr('Enter a six-digit RGB color.', '请输入 6 位十六进制颜色。')
    : !sample ? tr('Choose a different color.', '请选择另一种颜色。')
    : trialMessage(tr, sample, ready === original));

  const reset = () => {
    setOrigin('');
    setCursor(undefined);
    setSelection(undefined);
    play(false);
    setRejected('');
  };
  const chooseBeat = (index: number) => {
    play(false);
    setCursor(index);
    if (scope === 'selection') {
      const next = wanted.has(index) ? selected.filter(i => i !== index) : [...selected, index];
      setSelection(next);
      setCursor(next.at(-1) ?? index);
    }
  };
  const download = () => {
    if (!sample) return;
    const file = { mode: 'trial', operation_id: 'color-' + crypto.randomUUID(),
      base_revision: revision, changes: sample.changes };
    triggerDownload(new Blob([JSON.stringify(file, null, 2)], { type: 'application/json' }),
      `${source.entity_id}-${part}.trial.json`);
  };
  const accept = () => {
    if (!canApply || !sample || applying) return;
    setCommitting(true);
    play(false);
    request({ op: 'accept', revision: sample.revision }, result => {
      if (result.kind === 'accepted') {
        void apply(result.drawing, sample.bytes, to).finally(close);
      } else {
        setCommitting(false);
        if (result.kind === 'error') setRejected(result[lang]);
      }
    });
  };

  return <dialog ref={dialog} className="vx-color-dialog" aria-labelledby="vx-color-title"
    onCancel={event => applying ? event.preventDefault() : close()} onKeyDown={event => event.stopPropagation()}>
    <header className="vx-color-row">
      <Palette size={17} color={COLORS.accent} />
      <strong id="vx-color-title">{tr('Local color', '局部改色')}</strong>
      <span>{actor} · {rep}</span>
      <button className="vx-btn vx-btn-ghost" type="button" aria-label={tr('Close editor', '关闭改色')}
        disabled={applying} onClick={close}><IconClose /></button>
    </header>
    <fieldset disabled={applying} className="vx-color-content">
      <div className="vx-color-left">
        <ColorPreview scene={scene} drawing={drawing} source={original} candidate={sample?.bytes}
          pending={!!step && waiting} action={action}
          time={time} playing={playing} play={play} ready={setReady} />
        <div className="vx-color-timing">
          <div className="vx-color-row">
            <span>{tr('Range', '改色范围')}</span>
            <div className="vx-color-switch">
              {(['current', 'selection', 'action'] as const).map(value =>
                <button key={value} type="button" aria-pressed={scope === value}
                  onClick={() => { setScope(value); setSelection(undefined); }}>
                  {value === 'current' ? tr('Current beat', '当前拍点')
                    : value === 'selection' ? tr('Selected beats', '选中拍点') : tr('Full action', '整个动作')}
                </button>)}
            </div>
          </div>
          <div className="vx-color-beats">
            {hits.map(b => {
              const label = `#${b.beat + 1} · ${b.time_ms} ms · ${b.pixels} px`;
              return <button type="button" key={b.beat} title={label} aria-label={label}
                className="vx-btn" aria-pressed={!!b.pixels && (scope === 'action' || wanted.has(b.beat))} aria-current={beat === b.beat}
                onClick={() => chooseBeat(b.beat)} disabled={scope === 'selection' && !b.pixels}>
                <span>{b.beat + 1}</span><small>{b.pixels}</small>
              </button>;
            })}
          </div>
          <div className="vx-color-row vx-color-total">
            <span>{tr('Visible pixels per beat', '每拍命中像素')}</span>
            <b>{rows.length} / {hits.length} {tr('beats', '拍')} · {pixels} px</b>
          </div>
        </div>
      </div>
      <div className="vx-color-options">
        <div className="vx-color-row">
          <label>{tr('Part', '部件')}
            <select className="vx-input" aria-label={tr('Part', '部件')} value={part} onChange={e => { reset(); setPart(e.target.value); }}>
              {layers.map(l => <option key={l.part} value={l.part}>
                {(courier && lang === 'zh' && AIRMAIL.partsZh.get(l.part)) || l.part}
                {source.parts[l.part].locked?.includes('color') ? tr(' · locked', ' · 锁定') : ''}</option>)}
            </select>
          </label>
          <label>{tr('Action', '动作')}
            <select className="vx-input" aria-label={tr('Action', '动作')} value={action} onChange={e => { reset(); setAction(e.target.value); }}>
              {actions.map(key => <option key={key} value={key}>
                {key === '__rest' ? tr('Rest', '静止') : courier && key === 'express' ? tr('Express', '极速投递')
                  : shortClipLabel(key, lang)}</option>)}
            </select>
          </label>
        </div>
        <section>
          <div className="vx-color-row">
            <span>{tr('Source color', '原色')}</span><code>{from?.toUpperCase()}</code>
          </div>
          <div className="vx-color-swatches">
            {palette.map(hex => <button type="button" key={hex} aria-pressed={hex === from}
              aria-label={tr('Source color', '原色') + ' ' + hex} title={hex}
              style={{ backgroundColor: hex }} onClick={() => {
                setOrigin(hex);
                setSelection(undefined);
                play(false);
                if (scope === 'action' && info) {
                  const matches = colorHits(info, hex);
                  if (!matches.some(b => b.beat === beat && b.pixels))
                    setCursor(matches.find(b => b.pixels)?.beat);
                }
              }} />)}
          </div>
        </section>
        <section>
          <label htmlFor="vx-color-hex">{tr('New color', '新颜色')}</label>
          <div className="vx-color-row">
            <input type="color" value={valid ? to : '#000000'} disabled={locked}
              aria-label={tr('Color picker', '取色器')} onChange={e => setTint(e.target.value)} />
            <input id="vx-color-hex" aria-label={tr('New color', '新颜色')} className="vx-input" value={tint} disabled={locked} spellCheck={false}
              maxLength={7} onChange={e => setTint(e.target.value)} />
          </div>
          <div className="vx-color-swatches">
            {tints.map(hex => <button type="button" key={hex} aria-pressed={hex === to} disabled={locked}
              aria-label={tr('Use', '使用') + ' ' + hex} title={hex}
              style={{ backgroundColor: hex }} onClick={() => setTint(hex)} />)}
          </div>
        </section>
        <p>{tr('Only visible pixels on this part change. Other actors, covered pixels and opacity stay the same.',
          '只改该部件的可见像素，保留原透明度。被遮挡的部分、其他部件和角色保持原样。')}</p>
        {action !== scene.clip && <p>{tr('Only the chosen action changes. The project keeps its starting clip and time.',
          '只修改所选动作的颜色，作品仍按原动作和原时间起播。')}</p>}
      </div>
    </fieldset>
    <footer className="vx-color-row">
      <span role="status" className={error || locked || sample && !sample.eligible ? 'vx-color-warning' : ''}>{message}</span>
      {sample?.review && sample.eligible && <button className="vx-btn" type="button" onClick={download}>
        <IconDownload size={12} />{tr('Download trial', '下载试改文件')}</button>}
      <button type="button" className="vx-btn" onClick={close} disabled={applying}>{tr('Cancel', '取消')}</button>
      <button type="button" className="vx-btn vx-btn-primary" onClick={accept} disabled={applying || !canApply}>
        {tr('Create new look', '生成新造型')}</button>
    </footer>
  </dialog>;
}
