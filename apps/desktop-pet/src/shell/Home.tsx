import { useEffect, useRef, useState, type ReactNode } from 'react';
import {
  BookHeart,
  Cable,
  Check,
  DoorOpen,
  Ellipsis,
  GripHorizontal,
  HeartPulse,
  House,
  LampDesk,
  Minus,
  Palette,
  PawPrint,
  Power,
  RotateCcw,
  Sparkles,
  X,
} from 'lucide-react';
import { CreationStage } from '../creation/Stage.tsx';
import { hasCourier } from '../creation/courier.ts';
import { roomOf } from '../creation/project.ts';
import { CreativeRoom, CreativeTrip, Workspace, Review } from './Creation.tsx';
import { Scene } from '../art/Scene.tsx';
import { Visitor } from '../art/visitor/index.tsx';
import { actions, isAction } from '../art/visitor/actions.ts';
import { length as actionLength } from '../art/visitor/timing.ts';
import { character, hash, house } from '../world/change.ts';
import { here } from '../world/space.ts';
import type { World } from '../world/schema.ts';
import type { Desktop, Snapshot } from '../world/runtime.ts';
import { Arrange, EditHouse, EditResident, Trip, type Run } from './Editor.tsx';
import { ConnectionsPanel, Journal, useConnections } from './Connections.tsx';
import { drag, quit, useSignal, useWindow } from './life.ts';
import { useDaily, useResident } from '../life/session.ts';
import { Daily } from './Daily.tsx';
import { ResizeGrip, SizePicker, usePetSize } from './Size.tsx';

const panels = {
  journal: '记忆',
  links: '连接与设置',
  room: '布置这里',
  trip: '出门',
  resident: '伙伴的样子',
  house: '小家',
  more: 'Voxlet',
  actions: '小龙女的动作',
  daily: '日常',
  creation: '作品',
  review: '改动明细',
};
type Panel = keyof typeof panels;
const location = (w: World) => roomOf(w)?.name ?? here(w)?.name ?? w.home?.name;

function Sheet({ panel, close, children }: { panel: Panel; close: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = dialog.current!;
    el.showModal();
    // Anchor on open and native resize, never during a slider drag.
    const position = () => {
      const regions = Array.from(
        el.parentElement!.querySelectorAll('.touch[data-hit], .touch [data-hit]'),
        (node) => node.getBoundingClientRect()
      );
      if (!regions.length) return;
      const left = Math.min(...regions.map((r) => r.left));
      const right = Math.max(...regions.map((r) => r.right));
      const width = el.offsetWidth;
      const margin = 10;
      const space = innerWidth - right;
      const onRight = space >= width + margin || space > left;
      const x = onRight ? right + margin : left - width - margin;
      el.style.marginLeft = Math.round(Math.max(margin, Math.min(innerWidth - width - margin, x))) + 'px';
    };
    if (panel === 'more') {
      position();
      window.addEventListener('resize', position);
    }
    return () => {
      window.removeEventListener('resize', position);
      el.close();
    };
  }, [panel]);
  return (
    <dialog
      ref={dialog}
      data-panel={panel}
      data-hit=""
      aria-label={panels[panel]}
      onCancel={close}
      onClick={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div className="sheet">
        <header>
          <h2 onMouseDown={drag}>{panels[panel]}</h2>
          <button aria-label="关闭" onClick={close}>
            <X />
          </button>
        </header>
        <div className="scroll">{children}</div>
      </div>
    </dialog>
  );
}

function Decision({ desktop, state, details }: { desktop: Desktop; state: Snapshot; details: () => void }) {
  const { command, source, change } = state.draft!;
  const pending = command.op === 'compose' && state.preview?.state !== 'ready';
  const caption = command.op === 'remember' ? command.text : change.title;
  const progress = state.preview?.state === 'failed' ? '无法预览' : '正在生成预览…';
  return (
    <div className="decision" data-hit="">
      <div className="proposal" onMouseDown={command.op === 'remember' ? undefined : drag}>
        {source && <small>{source}</small>}
        <strong className={command.op === 'remember' ? 'memory' : undefined} role="status">
          {pending ? progress : caption}
        </strong>
      </div>
      {command.op === 'compose' && (
        <button aria-label="改动明细和关联地点" title="改动明细和关联地点" onClick={details}>
          <Ellipsis />
        </button>
      )}
      <button aria-label="取消" title="取消" onClick={desktop.cancel}>
        <X />
      </button>
      <button className="primary" disabled={pending} onClick={() => void desktop.accept().catch(desktop.fail)}>
        <Check />
        {command.op === 'remember' ? '记住' : '确认'}
      </button>
    </div>
  );
}

export function Home({ desktop, state }: { desktop: Desktop; state: Snapshot }) {
  const { book, busy, draft, error } = state;
  const w = book.world;
  const person = w.creation?.resident ?? w.resident;
  const [panel, setPanel] = useState<Panel>();
  const [expanded, expand] = useState(false);
  const [hover, setHover] = useState(false);
  const hideDock = useRef<number>(0);
  useEffect(() => () => window.clearTimeout(hideDock.current), []);
  const [focus, setFocus] = useState(false);
  const [happy, smile] = useState(false);
  const [artReady, setArtReady] = useState(false);
  const root = useRef<HTMLElement>(null);
  const gaze = useRef<{ x: number; y: number; clientX: number } | null>(null);
  const press = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const api = useConnections(desktop, book);
  const size = usePetSize(desktop.fail);
  const mood = useSignal();
  const life = useDaily(desktop, state, api.settings.life);
  const connected = api.links.some((l) => l.edit) || api.service.links.some((l) => l.edit);
  const recent = api.service.links.some((l) => api.service.recent(l.id));
  useEffect(() => {
    if (api.service.pending && !busy && !draft) setPanel('links');
  }, [api.service.pending?.id, busy, draft]);
  const visible = state.motion?.world ?? draft?.change.next.world ?? w;
  const occupant = visible.creation?.resident ?? visible.resident;
  const place = location(visible);
  const changingWorld = draft && !['remember', 'revise', 'forget'].includes(draft.command.op);
  const showPlace = !!place && (expanded || !!state.motion || changingWorld);
  const preview = !!draft && !busy;
  const compact = !showPlace && !(draft?.command.op === 'compose' && visible.creation);
  const roaming = compact && hasCourier(visible);
  const canTouch = (visible.creation && !roaming) || artReady;
  const paused = !!panel || !!draft || busy || size.dragging;
  const { scene, pose, away, onPresented } = useResident(
    life,
    state,
    compact,
    paused || happy || roaming,
    mood
  );
  const controls = !panel && !draft && !busy && (showPlace || hover || focus || size.dragging);
  const close = () => setPanel(undefined);
  const create = () => setPanel('creation');
  const run: Run = (command, review = false) => {
    close();
    void desktop.submit(command, review).catch(desktop.fail);
  };
  const position = useWindow(root);
  useEffect(() => {
    if (!draft) {
      setPanel((p) => (p === 'review' ? undefined : p));
      return;
    }
    if (!changingWorld && busy) return;
    close();
    setHover(false);
    setFocus(false);
    // A proposal can temporarily show a room to rehearse new rules. Keep
    // the user's desktop mode after accepting a change of routine or gait.
    const c = draft.command;
    const tuning =
      c.op === 'compose' &&
      (c.locomotion !== undefined || c.behavior !== undefined) &&
      !c.place &&
      !c.related?.length &&
      !c.resident &&
      !c.assets?.length;
    if (busy && changingWorld && !tuning) expand(!!location(draft.change.next.world));
  }, [draft, busy, changingWorld]);
  useEffect(() => {
    const request = state.performance;
    if (!request) return;
    if (hasCourier(w) && ['visitor', 'resident'].includes(request.actor) && isAction(request.action)) {
      if (
        request.actor === 'visitor' ||
        ['fly', 'peek', 'return', 'chase', 'hover', 'run', 'glance', 'walk'].includes(request.action)
      )
        expand(false);
      const timer = setTimeout(() => desktop.finishPerformance(request), actionLength[request.action] + 300);
      return () => clearTimeout(timer);
    }
    if (person && request.actor !== 'resident') expand(true);
  }, [state.performance, desktop, w]);
  useEffect(() => {
    if (!happy) return;
    const timer = setTimeout(() => smile(false), 900);
    return () => clearTimeout(timer);
  }, [happy]);
  const pet = () => {
    if (!draft && !busy) {
      life.pet(Date.now());
      smile(true);
    }
  };
  const sceneProps = {
    state: scene,
    compact,
    pose: happy ? ('happy' as const) : pose,
    onItem: (id: string) => (away ? setPanel('trip') : run({ op: 'use', id })),
    onPet: pet,
  };
  const title = occupant?.name ?? '小龙女 · 星桥信使';
  const seed = hash(book.id);
  return (
    <main
      ref={root}
      className="nest"
      style={size.style}
      onKeyDown={(e) => {
        if (panel || busy) return;
        if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && !draft) {
          e.preventDefault();
          setPanel('more');
          return;
        }
        if (e.key !== 'Escape') return;
        if (draft) desktop.cancel();
        else {
          expand(false);
          setFocus(false);
        }
      }}
      onMouseDown={(e) => {
        if (e.altKey && !panel && e.button === 0) drag();
      }}
    >
      <div
        className={'island' + (showPlace ? ' place' : '') + (preview ? ' reviewing' : '')}
        onPointerEnter={() => {
          window.clearTimeout(hideDock.current);
          setHover(true);
        }}
        onPointerLeave={() => {
          // Allow a short crossing over click-through space without blocking the desktop.
          hideDock.current = window.setTimeout(() => setHover(false), 240);
          gaze.current = null;
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          if (!draft && !busy) setPanel('more');
        }}
        onFocus={(e) => {
          if (e.target.matches(':focus-visible')) setFocus(true);
        }}
        onBlur={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget)) setFocus(false);
        }}
      >
        <div
          className={!roaming ? 'display' : 'display greeting'}
          data-hit={showPlace || preview ? '' : undefined}
        >
          {visible.creation && !roaming ? (
            <CreationStage
              key={state.generation ?? 0}
              {...sceneProps}
              desktop={desktop}
              onPresented={state.motion?.presented ?? onPresented}
            />
          ) : visible.resident ? (
            <Scene {...sceneProps} onReady={setArtReady} onDoor={() => setPanel('trip')} />
          ) : (
            <Visitor
              onReady={setArtReady}
              desktop={desktop}
              look={visible.creation?.resident.look}
              gaze={gaze}
              mood={mood ?? state.atmosphere.mood}
              awake={hover}
              tap={happy}
              position={position}
              life={life}
              paused={paused}
              request={
                state.performance && ['visitor', 'resident'].includes(state.performance.actor)
                  ? state.performance
                  : undefined
              }
            />
          )}
          {!showPlace && !draft && !busy && (
            <button
              className="touch"
              disabled={!canTouch}
              data-hit={canTouch && !roaming ? '' : undefined}
              aria-label={title + '，轻点互动，拖动移位，右键打开菜单'}
              onPointerCancel={() => {
                // Pointer capture may end outside the transparent webview.
                press.current = null;
              }}
              onPointerDown={(e) => {
                if (e.button === 0 && !e.altKey) {
                  press.current = { x: e.clientX, y: e.clientY, moved: false };
                  e.currentTarget.setPointerCapture(e.pointerId);
                }
              }}
              onPointerMove={(e) => {
                const p = press.current;
                if (p && e.buttons === 1 && !p.moved && Math.hypot(e.clientX - p.x, e.clientY - p.y) > 4) {
                  p.moved = true;
                  if (!roaming || !desktop.visitor?.().ready) drag();
                  else window.dispatchEvent(new Event('voxlet-lift'));
                }
                if (!roaming) return;
                const r = e.currentTarget.getBoundingClientRect();
                gaze.current = {
                  x: (e.clientX - r.left) / r.width,
                  y: (e.clientY - r.top) / r.height,
                  clientX: e.clientX,
                };
              }}
              onClick={(e) => {
                if (!e.detail || !press.current?.moved) pet();
                press.current = null;
              }}
              onDoubleClick={() => (location(w) ? expand(true) : setPanel(connected ? 'creation' : 'links'))}
            >
              {roaming && (
                <>
                  <span data-hit={canTouch ? '' : undefined} className="horns" />
                  <span data-hit={canTouch ? '' : undefined} className="arms" />
                  <span data-hit={canTouch ? '' : undefined} className="lamp" />
                  <span data-hit={canTouch ? '' : undefined} className="feet" />
                </>
              )}
            </button>
          )}
          {showPlace && !draft && (
            <button className="location" onMouseDown={drag} title="拖动窗口">
              <GripHorizontal />
              {away ? '散步中 · ' + location(scene.book.world) : place}
            </button>
          )}
        </div>
        {preview ? (
          <Decision desktop={desktop} state={state} details={() => setPanel('review')} />
        ) : (
          !busy && (
            <div className="dock-space" data-hit={controls ? '' : undefined} data-visible={controls}>
              <nav aria-label="伙伴操作">
                {showPlace ? (
                  <>
                    <button title="回到桌面" aria-label="回到桌面" onClick={() => expand(false)}>
                      <Minus />
                    </button>
                    <button title="布置" aria-label="布置" onClick={() => setPanel('room')}>
                      <LampDesk />
                    </button>
                    <button title="出门" aria-label="出门" onClick={() => setPanel('trip')}>
                      <DoorOpen />
                    </button>
                    {w.here !== 'home' && (
                      <button title="回家" aria-label="回家" onClick={() => run({ op: 'travel', to: 'home' })}>
                        <House />
                      </button>
                    )}
                    {w.using && <button onClick={() => run({ op: 'use', id: 'stand' })}>起身</button>}
                  </>
                ) : (
                  <>
                    {place && (
                      <button aria-label="打开世界" title={place} onClick={() => expand(true)}>
                        <House />
                      </button>
                    )}
                    <button
                      className={recent ? 'online' : ''}
                      title={recent ? '最近在线 · 管理连接' : connected ? '管理连接' : '连接 AI'}
                      aria-label="连接与设置"
                      onClick={() => setPanel('links')}
                    >
                      <Cable />
                    </button>
                    <button title="作品" aria-label="作品" onClick={create}>
                      <Palette />
                    </button>
                  </>
                )}
                <button title="更多" aria-label="更多" onClick={() => setPanel('more')}>
                  <Ellipsis />
                </button>
                <ResizeGrip size={size} open={() => setPanel('more')} />
              </nav>
            </div>
          )
        )}
      </div>
      {error && !panel && (
        <div data-hit="" className="warning" role="alert">
          {error}
          <button aria-label="关闭提示" onClick={desktop.clearError}>
            <X />
          </button>
        </div>
      )}
      {panel && (
        <Sheet key={panel} panel={panel} close={close}>
          {error && (
            <p className="alert" role="alert">
              {error}
            </p>
          )}
          {panel === 'review' && draft && <Review state={state} desktop={desktop} close={close} />}
          {panel === 'links' && <ConnectionsPanel connections={api} />}
          {panel === 'journal' && <Journal desktop={desktop} book={book} api={api} />}
          {panel === 'daily' && (
            <Daily
              life={life}
              name={person?.name ?? '小龙女'}
              journal={() => setPanel('journal')}
              settings={() => setPanel('links')}
            />
          )}
          {panel === 'creation' && (
            <Workspace
              desktop={desktop}
              state={state}
              run={run}
              connected={connected}
              connect={() => setPanel('links')}
            />
          )}
          {panel === 'room' &&
            place &&
            (w.creation ? (
              <CreativeRoom state={state} run={run} create={create} />
            ) : (
              <Arrange world={w} run={run} />
            ))}
          {panel === 'trip' &&
            place &&
            (w.creation ? (
              <CreativeTrip state={state} run={run} create={create} />
            ) : (
              <Trip world={w} run={run} />
            ))}
          {panel === 'resident' && <EditResident current={w.resident ?? character(seed)} run={run} />}
          {panel === 'house' && <EditHouse current={w.home ?? house(seed)} run={run} />}
          {panel === 'actions' && hasCourier(w) && (
            <div className="actions">
              {Object.entries(actions).map(([action, label]) => (
                <button key={action} onClick={() => run({ op: 'perform', actor: 'visitor', action })}>
                  {label}
                </button>
              ))}
            </div>
          )}
          {panel === 'more' && (
            <>
              <SizePicker size={size} />
              <button className="row" onClick={() => setPanel('daily')}>
                <HeartPulse />
                日常
              </button>
              {hasCourier(w) && (
                <button className="row" onClick={() => setPanel('actions')}>
                  <Sparkles />
                  小龙女的动作
                </button>
              )}
              <button className="row" onClick={() => setPanel('journal')}>
                <BookHeart />
                记忆
              </button>
              {place && (
                <button
                  className="row"
                  onClick={() => {
                    expand(!expanded);
                    close();
                  }}
                >
                  <House />
                  {expanded ? '回到桌面' : place}
                </button>
              )}
              <hr />
              <button className="row" onClick={create}>
                <Palette />
                作品
              </button>
              {!w.creation && (
                <button className="row" onClick={() => setPanel('resident')}>
                  <PawPrint />
                  {person ? '调整形象' : '本地创建伙伴'}
                </button>
              )}
              {w.resident && (
                <button className="row" onClick={() => setPanel('house')}>
                  <House />
                  {w.home ? '改造小家' : '本地创建小家'}
                </button>
              )}
              {!!book.history.length && (
                <button className="row" onClick={() => run({ op: 'undo' }, true)}>
                  <RotateCcw />
                  撤销上一步
                </button>
              )}
              <button className="row" onClick={() => setPanel('links')}>
                <Cable />
                连接与设置
              </button>
              <hr />
              <button className="row" onClick={quit}>
                <Power />
                退出 Voxlet
              </button>
            </>
          )}
        </Sheet>
      )}
    </main>
  );
}
