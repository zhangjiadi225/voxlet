import { useEffect, useState } from 'react';
import { BookOpen, ChevronRight, Moon, Sun } from 'lucide-react';
import { actions } from '../art/visitor/actions.ts';
import { night, reasons, type Life } from '../life/index.ts';
import { weight } from '../life/memory.ts';
import './daily.css';

const meters = { energy: '精力', joy: '心情', curiosity: '好奇心', bond: '亲密度' } as const;
const sources = { self: '自主', menu: '你选的', signal: '心情', agent: '外部互动', touch: '回应你' };
const periods = ['凌晨', '上午', '下午', '晚上'];
const labels = { ...actions, pet: '摸摸头' };
const timestamp = new Intl.DateTimeFormat('zh-CN', {
  month: 'numeric',
  day: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
});

type Props = { life: Life; name: string; journal: () => void; settings: () => void };

export function Daily({ life, name, journal, settings }: Props) {
  const [confirm, ask] = useState(false);
  const [saving, setSaving] = useState(false);
  const [, refresh] = useState(0);
  useEffect(() => {
    let active = true;
    void life
      .open()
      .then(() => life.settled())
      .then(() => {
        if (active) refresh((n) => n + 1);
      });
    return () => {
      active = false;
    };
  }, [life]);
  const now = Date.now();
  const data = life.publicState();
  const { recent, routines } = life.state;
  const intent = life.active;
  const next = intent?.then ?? life.next;
  const habits = routines
    .filter((r) => weight(r, now) > 1)
    .sort((a, b) => weight(b, now) - weight(a, now))
    .slice(0, 3);
  if (!data.ready) return <p>正在翻看日常记录…</p>;
  const latest = recent[0];
  const lastReason = life.lastChoice?.source === 'self' ? reasons[life.lastChoice.reason] : '';
  const latestLine = !latest
    ? '刚刚相遇，慢慢熟悉彼此。'
    : latest.action === 'pet'
      ? '刚刚被你摸了摸头'
      : '上一次 · ' + labels[latest.action] + (lastReason ? '。' + lastReason : '');
  const status = !data.enabled
    ? '自主日常已暂停'
    : intent
      ? actions[intent.action]
      : data.mood === 'quiet'
        ? '想歇一会儿'
        : data.mood === 'happy'
          ? '心情很好'
          : data.mood === 'think'
            ? '有点好奇'
            : '自在休息';
  return (
    <div className="daily">
      <section className="daily-now">
        <h3>
          {night(now) ? <Moon /> : <Sun />}
          {name} · {status}
        </h3>
        <p>
          {!data.enabled ? '可以在连接与设置中恢复。' : intent ? reasons[intent.reason] : latestLine}
          {data.enabled && next ? '，接着想' + actions[next] + '。' : ''}
        </p>
        <div className="vitals">
          {(Object.keys(meters) as (keyof typeof meters)[]).map((key) => (
            <div key={key}>
              <span>
                {meters[key]}
                <b>{data[key]}</b>
              </span>
              <meter min={0} max={100} value={data[key]} aria-label={meters[key]} />
            </div>
          ))}
        </div>
        <small>
          <BookOpen />
          翻阅笔记 · {data.knowledge} 次
        </small>
      </section>
      {life.error && (
        <p className="alert" role="alert">
          {life.error}
        </p>
      )}
      {habits.length > 0 && (
        <section>
          <h3>慢慢养成的习惯</h3>
          {habits.map((h) => (
            <p key={h.action + h.period}>
              {periods[h.period]}常一起{actions[h.action]}
            </p>
          ))}
        </section>
      )}
      <button className="row" onClick={data.enabled ? journal : settings}>
        {data.enabled ? '记住喜欢或不喜欢的事' : '连接与设置'}
        <ChevronRight />
      </button>
      <section>
        <h3>最近的足迹</h3>
        {!recent.length && <p>第一次活动结束后，会留在这里。</p>}
        {recent.slice(0, 6).map((e, i) => (
          <div className="footprint" key={i}>
            <span>{labels[e.action]}</span>
            <small>{sources[e.source]}</small>
            <time>{timestamp.format(e.at)}</time>
          </div>
        ))}
      </section>
      <details>
        <summary>本机日常记录</summary>
        <p>
          日常会参考「记忆」里已确认的偏好。你经常选的动作会慢慢成为习惯。清空后，状态、习惯和足迹会重新开始。家、作品和偏好都会保留。
        </p>
        {confirm ? (
          <div className="pair">
            <button disabled={saving} onClick={() => ask(false)}>
              取消
            </button>
            <button
              className="danger"
              disabled={saving}
              onClick={async () => {
                setSaving(true);
                await life.reset(Date.now());
                setSaving(false);
                ask(false);
              }}
            >
              确认清空
            </button>
          </div>
        ) : (
          <button className="danger" disabled={data.storage === 'unavailable'} onClick={() => ask(true)}>
            清空日常记录
          </button>
        )}
      </details>
    </div>
  );
}
