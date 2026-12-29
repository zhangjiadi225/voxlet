import { useRef, useState } from 'react';
import {
  Check,
  ChevronRight,
  Download,
  Footprints,
  FolderOpen,
  House,
  Pencil,
  Plus,
  Trash2,
  WandSparkles,
} from 'lucide-react';
import type { Desktop, Snapshot } from '../world/runtime.ts';
import type { Actor, Position } from '../creation/schema.ts';
import { courierAsset } from '../creation/courier.ts';
import { actions, isAction } from '../art/visitor/actions.ts';
import { assetFor, exportProject, reposition, roomOf } from '../creation/project.ts';
import { creationUnavailable } from '../creation/support.ts';
import { download, importDesign } from '../creation/files.ts';
import type { Run } from './Editor.tsx';
import guide from '../../skills/voxlet-desktop/SKILL.md?raw';

type PanelProps = { state: Snapshot; run: Run; create: () => void };
export function CreativeTrip({ state, run, create }: PanelProps) {
  const w = state.book.world;
  return (
    <>
      <button className="primary" onClick={create}>
        <Plus />
        创作与导入
      </button>
      {w.creation!.places.map((p) => (
        <button
          className="row"
          key={p.id}
          disabled={p.id === w.here}
          onClick={() => run({ op: 'travel', to: p.id })}
        >
          {p.id === 'home' ? <House /> : <Footprints />}
          {p.name}
          {p.id === w.here ? <small>就在这里</small> : <ChevronRight />}
        </button>
      ))}
    </>
  );
}

export function CreativeRoom({ state, run, create }: PanelProps) {
  const w = state.book.world,
    room = roomOf(w)!;
  const [current, edit] = useState<Actor>();
  if (current)
    return (
      <Placement
        key={current.id}
        actor={current}
        save={(item) =>
          run(
            {
              op: 'compose',
              place: item ? { id: room.id, objects: [item] } : { id: room.id, remove: [current.id] },
            },
            true
          )
        }
      />
    );
  return (
    <>
      <button className="primary" onClick={create}>
        <WandSparkles />
        创作与导入
      </button>
      {room.objects.map((o) => (
        <div key={o.id} className="row">
          <span>
            {o.name}
            <small>{o.position.join(' · ')}</small>
          </span>
          {(o.use || o.destination) && (
            <button onClick={() => run({ op: 'use', id: o.id })}>{o.use?.label ?? '前往'}</button>
          )}
          <button aria-label={'调整' + o.name} onClick={() => edit(o)}>
            <Pencil />
          </button>
        </div>
      ))}
      {w.using && <button onClick={() => run({ op: 'use', id: 'stand' })}>结束互动</button>}
    </>
  );
}

function Placement({ actor, save }: { actor: Actor; save: (next?: Actor) => void }) {
  const [name, setName] = useState(actor.name);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        const fields = new FormData(e.currentTarget);
        const position = actor.position.map((_, i) => Number(fields.get('position' + i))) as Position;
        save(
          reposition({ ...actor, name }, position, Number(fields.get('angle')), Number(fields.get('scale')))
        );
      }}
    >
      <label>
        物件名称
        <input required maxLength={120} value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <div className="tiles">
        {['左右', '纵深', '高度'].map((text, i) => (
          <label key={text}>
            {text}
            <input type="number" required name={'position' + i} defaultValue={actor.position[i]} step="any" />
          </label>
        ))}
      </div>
      <div className="pair">
        <label>
          朝向（度）
          <input type="number" required name="angle" step="any" defaultValue={actor.yaw_deg ?? 0} />
        </label>
        <label>
          大小（倍）
          <input type="number" required name="scale" min={0} step="any" defaultValue={actor.scale ?? 1} />
        </label>
      </div>
      <button className="primary">
        <Check />
        预览摆放
      </button>
      <button type="button" className="danger" onClick={() => save()}>
        <Trash2 />
        收起这件物品
      </button>
    </form>
  );
}

export function Workspace({
  desktop,
  state,
  run,
  connect,
  connected,
}: {
  desktop: Desktop;
  state: Snapshot;
  run: Run;
  connect: () => void;
  connected: boolean;
}) {
  const { book } = state;
  const unavailable = creationUnavailable();
  const art = book.world.creation;
  const actions =
    art && art.resident.asset !== courierAsset
      ? Object.keys(assetFor(book.library, art, art.resident.asset).source.actions ?? {})
      : [];
  const file = useRef<HTMLInputElement>(null);
  const [style, write] = useState(art?.style ?? '');
  return (
    <>
      {art && (
        <div className="intro">
          <small>
            第 {book.revision} 版 · {art.assets.length} 份源稿
          </small>
          <h3>{art.resident.name} 的世界</h3>
        </div>
      )}
      <p>
        {connected
          ? '在已配对的 AI 里提出改动，预览会出现在桌面上。'
          : '配对后，直接在外部 AI 里说出你的想法。也可以导入已有作品。'}
      </p>
      {unavailable && (
        <p className="alert" role="status">
          {unavailable}
        </p>
      )}
      {art && (
        <details>
          <summary>风格说明</summary>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              run({ op: 'compose', style }, true);
            }}
          >
            <label>
              给下次创作的风格说明
              <textarea
                rows={3}
                value={style}
                maxLength={4096}
                placeholder="光线、质感、比例，或想保留的细节…"
                onChange={(e) => write(e.target.value)}
              />
            </label>
            {style !== art.style && <button>更新说明，保留画面</button>}
          </form>
        </details>
      )}
      {!!actions.length && (
        <details>
          <summary>伙伴的动作 · {actions.length}</summary>
          <div className="chips">
            {actions.map((action) => (
              <button key={action} onClick={() => run({ op: 'perform', actor: 'resident', action })}>
                {action}
              </button>
            ))}
          </div>
        </details>
      )}
      <button className={connected ? 'row' : 'primary'} onClick={connect}>
        <WandSparkles />
        {connected ? '管理连接' : '连接创作 AI'}
      </button>
      <button className="row" onClick={() => file.current?.click()}>
        <FolderOpen />
        导入创作提案
        <ChevronRight />
      </button>
      <input
        hidden
        ref={file}
        type="file"
        accept=".json,application/json"
        onChange={(e) => {
          const input = e.target.files?.[0];
          e.target.value = '';
          if (input) void importDesign(input, desktop).catch(desktop.fail);
        }}
      />
      {art && (
        <button
          className="row"
          onClick={() => download('voxlet-world.json', JSON.stringify(exportProject(book)))}
        >
          <Download />
          导出世界源稿
        </button>
      )}
      <button className="row" onClick={() => download('SKILL.md', guide)}>
        <Download />
        下载 AI 创作指南
      </button>
      <p>
        导入含 compose 指令的 JSON 文件。世界源稿包含作品和附带的生成代码，不包含私人记忆。程序代码只作存档。
      </p>
    </>
  );
}

export function Review({ state, desktop, close }: { state: Snapshot; desktop: Desktop; close: () => void }) {
  const draft = state.draft!;
  const command = draft.command;
  if (command.op !== 'compose') return null;
  const art = draft.change.next.world.creation!;
  const changed = new Set(command.assets?.map((a) => a.id));
  const rooms = art.places.filter(
    (p) =>
      p.id === command.place?.id ||
      command.related?.some((r) => p.id === r.id) ||
      command.look !== undefined ||
      command.locomotion !== undefined ||
      command.behavior !== undefined ||
      command.resident ||
      changed.has(art.resident.asset) ||
      p.objects.some((o) => changed.has(o.asset))
  );
  const target = draft.change.next.world.here;
  const reviewPlaces = art.places.filter((p) => p.id === target || rooms.includes(p));
  const removed = [command.place, ...(command.related ?? [])].flatMap((p) => p?.remove ?? []);
  const movement = command.locomotion;
  const behavior = command.behavior;
  const clipName = (id: string) => (art.resident.asset === courierAsset && isAction(id) ? actions[id] : id);
  return (
    <div className="review-detail">
      <p>
        {state.preview?.state === 'preparing'
          ? '正在检查源稿和关联场景…'
          : state.preview?.state === 'failed'
            ? '预览失败，原来的世界还在。'
            : draft.change.title}
      </p>
      {reviewPlaces.some((room) => room.objects.some((o) => o.use)) && (
        <p>可在预览里点家具试用，点伙伴归位。试用位置不会保存。</p>
      )}
      {reviewPlaces.length > 1 && (
        <div className="chips" aria-label="预览地点">
          {reviewPlaces.map((p) => (
            <button
              key={p.id}
              disabled={state.preview?.state !== 'ready' || p.id === (state.preview?.place ?? target)}
              aria-pressed={p.id === (state.preview?.place ?? target)}
              onClick={() => {
                desktop.inspect(p.id);
                close();
              }}
            >
              {p.name}
              {p.id === target ? ' · 落脚处' : ''}
            </button>
          ))}
        </div>
      )}
      <details open>
        <summary>
          改动明细 · {changed.size} 份源稿 · {rooms.length} 个地点
          {removed.length ? ' · 移除 ' + removed.length + ' 件' : ''}
        </summary>
        {!state.book.world.creation && state.book.world.resident && (
          <p>保存后将把原来的伙伴转成可编辑动画，旧房间和家具转为独立静态图层。可撤销本次转换。</p>
        )}
        {command.style !== undefined && <p>风格说明 · {command.style || '清空'}</p>}
        {movement !== undefined && (
          <p>
            室内移动 · {movement ? (movement.speed ?? 1) + ' 倍速' : '恢复默认'}
            {movement?.runAt !== undefined && ' · 跑步距离 ≥ ' + movement.runAt}
            {movement?.flight?.enabled !== false &&
              (movement?.flyAt !== undefined || movement?.flight?.enabled) &&
              ' · 远距离飞行'}
          </p>
        )}
        {behavior !== undefined && (
          <p>
            自主活动 · {behavior ? (behavior.excursions === false ? '留在当前地点' : '允许串门') : '恢复默认'}
            {behavior?.rules?.map((rule, i) => (
              <span key={i}>
                <br />
                {actions[rule.action]} ·{' '}
                {rule.enabled === false
                  ? '暂停'
                  : rule.bias
                    ? rule.bias > 0
                      ? '增加偏好'
                      : '降低偏好'
                    : '调整节奏'}
              </span>
            ))}
          </p>
        )}
        {rooms.map((r) => (
          <p key={r.id}>
            {r.name} · {r.objects.map((o) => o.name).join('、') || '空场景'}
            {r.framing && ' · 自定义镜头'}
            {r.objects.map(
              ({ id, name, use }) =>
                use?.sequence && (
                  <span key={id}>
                    <br />
                    {name} · {use.sequence.map(clipName).join(' → ')}
                  </span>
                )
            )}
          </p>
        ))}
        {removed.length > 0 && <p>移除 · {removed.join('、')}</p>}
        {command.assets?.map((a) => (
          <div key={a.id}>
            <p>
              {a.id} · {a.rep} {a.program ? ' · 含生成代码（仅保存）' : ''}
            </p>
            {a.program && <pre>{a.program}</pre>}
          </div>
        ))}
      </details>
    </div>
  );
}
