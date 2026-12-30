import { useEffect, useMemo, useRef, useState } from 'react';
import {
  createVoxletLayer,
  loadBundledVoxletWasm,
  VoxletEffects,
  VoxletStage,
  type VoxletPixelGridRecipe,
} from '@voxlet/web';
import type { Mood } from '../world/schema.ts';
import type { Snapshot } from '../world/runtime.ts';
import { contact, contents, height, here, occupant, sites, width } from '../world/space.ts';
import { residentRecipe } from './resident.ts';
import { activity, drawScene } from './drawScene.ts';
import { mountLayer, type LayerState } from './layer.ts';

function useBundle(recipe?: VoxletPixelGridRecipe) {
  const [bundle, setBundle] = useState<{ recipe: VoxletPixelGridRecipe; bytes: Uint8Array }>();
  useEffect(() => {
    if (!recipe || !('gpu' in navigator)) return;
    let active = true;
    void loadBundledVoxletWasm()
      .then(async (module) => {
        const compiler = module as typeof module & { craftPixelToVxc?: (recipe: string) => Uint8Array };
        if (!compiler.craftPixelToVxc || !active) return;
        await compiler.default?.();
        if (active) setBundle({ recipe, bytes: compiler.craftPixelToVxc(JSON.stringify(recipe)) });
      })
      .catch(() => {
        /* Resident still renders through the GPU particle layer when the compiler bundle is unavailable. */
      });
    return () => {
      active = false;
    };
  }, [recipe]);
  return bundle?.recipe === recipe ? bundle?.bytes : undefined;
}

type Props = {
  state: Snapshot;
  compact: boolean;
  pose?: Mood;
  onReady: (ready: boolean) => void;
  onItem: (id: string) => void;
  onDoor: () => void;
  onPet: () => void;
};

export function Scene({ state, compact, pose, onReady, onItem, onDoor, onPet }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const surface = useRef<ReturnType<typeof mountLayer> | null>(null);
  const batchRef = useRef<VoxletEffects | null>(null);
  const [layerState, setLayerState] = useState<LayerState>({ phase: 'loading', reason: '' });
  const { book, draft, motion, atmosphere } = state;
  const world = motion?.world ?? draft?.change.next.world ?? book.world;
  const portraitOnly = !world.home || (draft?.command.op === 'resident' && !motion);
  const signature = JSON.stringify(world.resident);
  const recipe = useMemo(() => (signature ? residentRecipe(JSON.parse(signature)) : undefined), [signature]);
  const bytes = useBundle(recipe);
  const [loaded, setLoaded] = useState<Uint8Array>();
  const [bad, setBad] = useState<Uint8Array>();
  const gpu = !!bytes && bytes === loaded && bytes !== bad;
  const [reduce, setReduce] = useState(() => matchMedia('(prefers-reduced-motion: reduce)').matches);
  useEffect(() => {
    const query = matchMedia('(prefers-reduced-motion: reduce)');
    const change = () => setReduce(query.matches);
    query.addEventListener('change', change);
    return () => query.removeEventListener('change', change);
  }, []);
  const active = motion ? 'walk' : activity(world, pose ?? atmosphere.mood);
  const clip = useMemo(
    () => ({ cmd: 'playActorClip' as const, actor_id: 'hero_sprite', clip_id: active }),
    [active]
  );

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    onReady(false);
    if (!('gpu' in navigator)) {
      setLayerState({ phase: 'failed', reason: '当前窗口没有 WebGPU，无法渲染场景。' });
      return;
    }
    setLayerState({ phase: 'loading', reason: '' });
    const mounted = mountLayer(el, createVoxletLayer, (state) => {
      setLayerState(state);
      onReady(state.phase === 'ready');
    });
    surface.current = mounted;
    return () => {
      mounted.dispose();
      surface.current = null;
      onReady(false);
    };
  }, [onReady]);

  useEffect(() => {
    const mounted = surface.current;
    if (!mounted) return;
    const batch = (batchRef.current ??= new VoxletEffects(width, height));
    const weather = atmosphere.weather ?? world.home?.weather ?? 'clear';
    return mounted.start((gpuLayer, now) => {
      const ms = reduce ? 0 : now;
      const actor = drawScene(batch, {
        world,
        recipe,
        active,
        weather,
        compact,
        portraitOnly,
        drawActor: !gpu,
        ms,
        now,
        motion,
      });
      if (!gpuLayer.draw(batch)) return false;
      if (actor && layer.current) {
        // craft-pixel frames use a 1.28 × orthographic height and the sole is row 37/40.
        const size = 51.2 * actor.scale;
        Object.assign(layer.current.style, {
          left: ((actor.x - size / 2) / width) * 100 + '%',
          top: ((actor.y - 42 * actor.scale) / height) * 100 + '%',
          width: (size / width) * 100 + '%',
          height: (size / height) * 100 + '%',
          transform: actor.left ? 'scaleX(-1)' : 'none',
        });
      }
      return true;
    }, () => motion ? 16 : reduce ? null : compact ? 100 : 66);
  }, [recipe, world, active, atmosphere, portraitOnly, gpu, compact, motion, reduce, bytes, onReady]);

  return (
    <div
      className="scene"
      onClick={(e) => {
        if (layerState.phase !== 'ready' || state.busy || draft || compact) return;
        const bounds = e.currentTarget.getBoundingClientRect(),
          x = ((e.clientX - bounds.left) * width) / bounds.width,
          y = ((e.clientY - bounds.top) * height) / bounds.height;
        if (!world.home) return onPet();
        if (x >= 199 && y <= 101) return onDoor();
        const item = contents(world).find(
          (i) => Math.abs(sites[i.slot].x - x) < 19 && y > sites[i.slot].y - 34 && y < sites[i.slot].y + 3
        );
        if (item) return onItem(item.id);
        const p = contact(occupant(world));
        if (Math.abs(p.x - x) < 20 && Math.abs(p.y - y) < 33) onPet();
      }}
    >
      <canvas
        width={width}
        height={height}
        ref={canvas}
        role="img"
        style={layerState.phase === 'failed' ? { visibility: 'hidden' } : undefined}
        aria-label={
          world.resident
            ? [
                world.resident.name,
                here(world)?.name ?? world.home?.name,
                ...contents(world).map((i) => i.name),
              ]
                .filter(Boolean)
                .join(' · ')
            : '一团等待相遇的光'
        }
      />
      {bytes && bytes !== bad && layerState.phase !== 'failed' && (
        <div
          ref={layer}
          className="actor"
          style={{ visibility: gpu && layerState.phase === 'ready' ? 'visible' : 'hidden' }}
        >
          <VoxletStage
            transparent
            bundleBytes={bytes}
            packet={clip}
            interactive={false}
            paused={reduce}
            pixelUpscale={1}
            onSourceLoaded={setLoaded}
            onError={() => setBad(bytes)}
          />
        </div>
      )}
      {(layerState.phase === 'failed' || (!compact && layerState.phase === 'loading')) && (
        <div
          className="art-loading"
          data-hit={compact ? '' : undefined}
          role={layerState.phase === 'failed' ? 'alert' : 'status'}
          style={{
            position: 'absolute',
            inset: 0,
            margin: 'auto',
            pointerEvents: layerState.phase === 'failed' ? 'auto' : 'none',
            ...(compact ? undefined : { width: '100%', height: '100%' }),
          }}
        >
          <strong>{layerState.phase === 'failed' ? '无法启动 GPU 渲染' : '正在准备画面…'}</strong>
          {layerState.phase === 'failed' && layerState.reason && <span>{layerState.reason}</span>}
        </div>
      )}
    </div>
  );
}
