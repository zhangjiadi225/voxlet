import { useEffect, useMemo, useRef, useState } from 'react';
import { VoxletStage, type VoxletStageHandle } from '@voxlet/web';
import { RotateCcw } from 'lucide-react';
import type { Desktop, Snapshot } from '../world/runtime.ts';
import type { Mood } from '../world/schema.ts';
import { compile } from './compile.ts';
import { affectedRooms, performancePackets, requestFor } from './scene.ts';
import { mountCourier, courierAsset } from './courier.ts';
import { present } from '../art/visitor/webkit.ts';
import { roomOf } from './project.ts';

type Props = {
  desktop: Desktop;
  state: Snapshot;
  compact: boolean;
  pose?: Mood;
  onItem: (id: string) => void;
  onPet: () => void;
  onPresented?: (ok: boolean) => void;
};
type Loaded = { key: string; draft?: Snapshot['draft']; bytes?: Uint8Array; error?: string };

// Capture only the current draft's drawing surface. Never read the window,
// the chrome, messages, the clipboard, the desktop or another client's draft.
function frame(stage: VoxletStageHandle | null) {
  const source = stage?.getCanvasElement();
  if (!source?.width || !source.height) throw Error('FRAME_UNAVAILABLE');
  const canvas = document.createElement('canvas');
  canvas.width = Math.min(1024, source.width);
  canvas.height = Math.round((canvas.width * source.height) / source.width);
  const c = canvas.getContext('2d');
  if (!c) throw Error('FRAME_UNAVAILABLE');
  present(() => stage!.stepDeterministic(0));
  c.drawImage(source, 0, 0, canvas.width, canvas.height);
  if (!c.getImageData(0, 0, canvas.width, canvas.height).data.some((v, i) => i % 4 === 3 && v > 0))
    throw Error('FRAME_UNAVAILABLE');
  return canvas.toDataURL('image/png').split(',')[1];
}

export function CreationStage({ desktop, state, compact, pose, onItem, onPet, onPresented }: Props) {
  const { draft, book, motion } = state;
  const preview = draft?.command.op === 'compose' && !state.busy ? draft : undefined;
  const selected = motion?.world === book.world ? book : (draft?.change.next ?? book);
  const reviewPlace = state.preview?.place;
  const world = useMemo(
    () =>
      reviewPlace && reviewPlace !== selected.world.here
        ? { ...selected.world, here: reviewPlace, using: null }
        : selected.world,
    [reviewPlace, selected.world]
  );
  const art = world.creation!;
  const courier = art.resident.asset === courierAsset;
  const room = compact ? undefined : roomOf(world);
  const stage = useRef<VoxletStageHandle>(null);
  const start = useRef<[number, number]>([0, 0]);
  const [loaded, setLoaded] = useState<Loaded>();
  const [reduced, setReduced] = useState(() => matchMedia('(prefers-reduced-motion: reduce)').matches);
  useEffect(() => {
    const query = matchMedia('(prefers-reduced-motion: reduce)');
    const change = () => setReduced(query.matches);
    query.addEventListener('change', change);
    return () => query.removeEventListener('change', change);
  }, []);
  // A movement, private note or passing mood must not rebuild the scene.
  // Pending edits can reuse an uncommitted revision, so also match the draft.
  const key = useMemo(() => JSON.stringify([art.resident, room, art.assets]), [art, room]);
  // Keep the accepted view available for cancellation and the departure
  // animation. Do not reuse a refused candidate at the same revision.
  const accepted = useRef<{ book: Snapshot['book']; scene: Loaded } | undefined>(undefined);
  const saved = accepted.current;
  const savedScene =
    !preview && saved && saved.book === selected && saved.scene.key === key ? saved.scene : undefined;
  const matching =
    loaded?.key === key &&
    (preview
      ? loaded.draft === preview
      : !loaded.draft || draft === loaded.draft || book.revision === loaded.draft.change.next.revision);
  const current = savedScene ?? (matching ? loaded : undefined);
  const validated = useRef<Snapshot['draft']>(undefined);
  useEffect(() => {
    if (draft) return;
    validated.current = undefined;
    if (savedScene) {
      if (loaded?.draft) setLoaded(savedScene);
      return;
    }
    if (!current?.bytes) return;
    const scene = { key, bytes: current.bytes };
    accepted.current = { book, scene };
    if (current.draft) setLoaded(scene);
  }, [book, draft, key, current, savedScene, loaded]);
  useEffect(() => {
    if (current) return;
    const controller = new AbortController();
    const prepare = async () => {
      try {
        const requests = [requestFor(art, selected.library, room)];
        if (preview && validated.current !== preview)
          for (const other of affectedRooms(book, selected))
            requests.push(requestFor(art, selected.library, other));
        const compiled = await compile(requests, controller.signal);
        const bytes = courier ? await mountCourier(compiled, art.resident.look) : compiled;
        if (!controller.signal.aborted) {
          validated.current = preview;
          setLoaded({ key, draft: preview, bytes });
        }
      } catch (e) {
        if (controller.signal.aborted) return;
        const error = e instanceof Error ? e.message : String(e);
        setLoaded({ key, draft: preview, error });
        if (preview) desktop.rendered(preview, error, world.here);
      }
    };
    void prepare();
    return () => controller.abort();
  }, [key, preview, current]);
  const mood = preview ? undefined : (pose ?? state.atmosphere.mood);
  const packets = useMemo(
    () =>
      performancePackets(
        world,
        selected.library,
        mood,
        motion,
        compact,
        state.performance,
        preview ? undefined : state.atmosphere.weather
      ),
    [world, selected.library, mood, motion, compact, state.performance, state.atmosphere.weather, preview]
  );
  const bytes = current?.bytes;
  const mounted = useRef<Uint8Array | null>(null);
  const [ready, setReady] = useState<Uint8Array>();
  const [manual, setManual] = useState<Uint8Array>();
  useEffect(() => {
    if (!bytes || !courier || manual !== bytes || !stage.current) return;
    const player = stage.current;
    let id = 0,
      last = performance.now(),
      frames = 0;
    const paint = (now: number) => {
      if (mounted.current !== bytes) return;
      const dt = Math.min(60, Math.max(0, now - last));
      if (frames < 2 || dt >= 1000 / 45) {
        present(() => player.stepDeterministic(reduced ? 0 : dt));
        last = now;
        if (++frames === 2) setReady(bytes);
      }
      if (!reduced || frames < 2) id = requestAnimationFrame(paint);
    };
    id = requestAnimationFrame(paint);
    return () => cancelAnimationFrame(id);
  }, [manual, bytes, courier, reduced, reduced ? packets : null]);
  // Stage loading reports a decode. Wait for actual animation-loop frames
  // before enabling the approval button.
  useEffect(() => {
    if (!preview || !bytes || ready !== bytes || current?.error) return;
    desktop.rendered(preview, () => frame(stage.current), world.here);
  }, [ready, bytes, preview, desktop, current?.error, world.here]);

  const [camera, selectCamera] = useState(0);
  const views = room?.cameras;
  useEffect(() => selectCamera(0), [bytes]);
  const failed = current?.error;
  useEffect(() => {
    if (failed) onPresented?.(false);
    else if (bytes && ready === bytes) onPresented?.(true);
  }, [onPresented, failed, bytes, ready]);
  if (!bytes || failed)
    return (
      <div className="scene art-loading" role={failed ? 'alert' : 'status'}>
        <strong>{failed ? '无法显示这份作品' : '正在合成画面…'}</strong>
        {failed && <span>{failed}</span>}
      </div>
    );
  return (
    <div className="scene art-view" aria-label={[art.resident.name, room?.name].filter(Boolean).join(' · ')}>
      <div
        className="art-canvas"
        onPointerDown={(e) => {
          start.current = [e.clientX, e.clientY];
        }}
        onPointerUp={(e) => {
          if (
            compact ||
            draft ||
            state.busy ||
            Math.hypot(start.current[0] - e.clientX, start.current[1] - e.clientY) > 5
          )
            return;
          const r = e.currentTarget.getBoundingClientRect();
          const hit = stage.current?.pickActorAt(
            ((e.clientX - r.left) / r.width) * 2 - 1,
            1 - ((e.clientY - r.top) / r.height) * 2,
            r.width / r.height
          );
          if (hit === 'resident') onPet();
          else if (hit && room?.objects.some((o) => o.id === hit && (o.use || o.destination))) onItem(hit);
        }}
      >
        <VoxletStage
          ref={stage}
          key={compact ? 'portrait' : 'stage'}
          bundleBytes={bytes}
          rawSurfelColor={courier}
          transparent={compact || !room}
          interactive={!compact}
          pixelUpscale={1}
          defaultDragMode="orbit"
          paused={reduced}
          packets={packets}
          morphOnSwitch={false}
          onSourceLoaded={(source) => {
            mounted.current = source;
            stage.current?.setRenderLoopPaused(courier);
            if (courier) setManual(source);
          }}
          onFpsSample={() => {
            if (mounted.current) setReady(mounted.current);
          }}
          onError={(message) => {
            accepted.current = undefined;
            setLoaded({ key, draft: preview, error: message });
            if (preview) desktop.rendered(preview, message, world.here);
          }}
        />
      </div>
      {!compact && !!views?.length && (
        <button
          className="camera"
          aria-label="切换或重置镜头"
          onClick={() => {
            const next = (camera + 1) % views.length;
            const { target, yaw_rad, pitch_rad, ortho_height_voxels } = views[next];
            stage.current?.sendPacket({ cmd: 'setCamera', target, yaw_rad, pitch_rad, ortho_height_voxels });
            selectCamera(next);
          }}
        >
          <RotateCcw />
          {views.length === 1 ? '归位' : views[camera % views.length].name}
        </button>
      )}
    </div>
  );
}
