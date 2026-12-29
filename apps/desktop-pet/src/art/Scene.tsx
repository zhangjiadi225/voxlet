import { useEffect, useMemo, useRef, useState } from 'react';
import { loadBundledVoxletWasm, VoxletStage, type VoxletPixelGridRecipe } from '@voxlet/web';
import type { Mood, World } from '../world/schema.ts';
import type { Snapshot } from '../world/runtime.ts';
import { contact, contents, height, here, occupant, sites, stride, width } from '../world/space.ts';
import { drawResident, residentRecipe, type Pose } from './resident.ts';
import { gate, precipitation, view } from './landscape.ts';
import { furniture, interior } from './interior.ts';
import { glow, oval, rect, type Brush } from './pixels.ts';

function portrait(c: Brush, ms: number, known: boolean) {
  for (let j = 0; j < 160; j++) {
    const f = j / 160;
    rect(
      c,
      0,
      j,
      256,
      1,
      'rgb(' + Math.floor(42 + 168 * f) + ',' + Math.floor(55 + 85 * f) + ',' + Math.floor(89 + 33 * f) + ')'
    );
  }
  glow(c, 128, 85, 105, '#ffdf9580');
  for (let i = 0; i < 42; i++) {
    const x = (i * 137) % 254,
      y = ((i * 47) % 116) + Math.sin(ms * 0.001 + i) * 2;
    rect(c, x, y, 1, 1, '#fff2c6');
    if (i % 5 === 0) {
      rect(c, x - 1, y, 3, 1, '#f7bc8788');
      rect(c, x, y - 1, 1, 3, '#f7bc8788');
    }
  }
  // Floating sod, layers of earth and tufts of grass.
  for (let y = 0; y < 22; y++) oval(c, 128, 140 - y, 40 + y, 8, y % 5 === 1 ? '#54394a' : '#704451');
  oval(c, 128, 119, 62, 15, '#6c7949');
  oval(c, 128, 116, 62, 15, '#adb861');
  for (let j = 0; j < 60; j++) {
    const x = 72 + ((j * 17) % 112),
      y = 115 + ((j * 13) % 8);
    rect(c, x, y - 1, 2, 2, '#87954e');
    if (j % 3 === 0) rect(c, x, y - 3, 1, 2, '#fff2aa');
  }
  if (!known) {
    const y = 73 + Math.sin(ms / 600) * 4;
    glow(c, 128, y, 49, '#ffbe4ce0');
    glow(c, 128, y, 28, '#fff4a1');
    for (let k = -16; k <= 16; k++) {
      const r = Math.round(14 * (1 - Math.pow(Math.abs(k) / 16, 0.44)));
      rect(c, 128 - r, y + k, r * 2 + 1, 1, '#fffbea');
    }
  }
}
const styles: Record<Mood, Pose> = {
  idle: 'idle',
  happy: 'happy',
  sleep: 'sleep',
  quiet: 'sit',
  think: 'think',
  read: 'read',
  talk: 'talk',
};
function activity(w: World, mood?: Mood): Pose {
  if (mood) return styles[mood];
  const kind = occupant(w)?.kind;
  if (kind === 'bed') return 'sleep';
  if (kind === 'chair' || kind === 'books') return 'read';
  if (kind === 'plant') return 'water';
  if (kind === 'table') return 'drink';
  if (kind === 'bench' || kind === 'pier') return 'sit';
  return 'idle';
}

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
        /* The same palette and frames also play in a CPU-only webview. */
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
  onItem: (id: string) => void;
  onDoor: () => void;
  onPet: () => void;
};
export function Scene({ state, compact, pose, onItem, onDoor, onPet }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null),
    layer = useRef<HTMLDivElement>(null);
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
    const c = canvas.current?.getContext('2d');
    if (!c) return;
    const place = here(world),
      items = contents(world),
      target = occupant(world);
    const weather = atmosphere.weather ?? world.home?.weather ?? 'clear';
    const scale = compact ? 3 : portraitOnly ? 3 : 1;
    let raf = 0,
      last = -1000;
    function draw(c: Brush, now: number) {
      const ms = reduce ? 0 : now;
      const progress = motion ? stride(motion.walk, now - motion.start) : undefined;
      const door =
        !!motion?.walk.travel && (motion.walk.arriving ? now - motion.start < 380 : !progress?.moving);
      c.clearRect(0, 0, width, height);
      if (!compact) {
        if (portraitOnly) portrait(c, ms, !!recipe);
        else if (place) {
          view(c, place, weather, ms);
          gate(c, place.accent, door);
          precipitation(c, weather, ms, place.seed);
        } else if (world.home) interior(c, world.home, weather, ms, door);
        if (!portraitOnly) for (const item of items) furniture(c, item);
      }
      const p = compact || portraitOnly ? { x: 128, y: compact ? 136 : 117 } : (progress ?? contact(target));
      if (recipe) {
        if (!target || progress || compact || portraitOnly)
          oval(c, Math.round(p.x), Math.round(p.y), 11 * scale, 2 * scale, '#281e363f');
        const x = Math.round(p.x),
          y = Math.round(p.y);
        if (!gpu)
          drawResident(
            c,
            recipe,
            progress && !progress.moving ? 'idle' : active,
            ms,
            x,
            y,
            progress?.left,
            scale
          );
        if (layer.current) {
          // craft-pixel frames use a 1.28 × orthographic height and the sole is row 37/40.
          const size = 51.2 * scale;
          Object.assign(layer.current.style, {
            left: ((x - size / 2) / width) * 100 + '%',
            top: ((y - 42 * scale) / height) * 100 + '%',
            width: (size / width) * 100 + '%',
            height: (size / height) * 100 + '%',
            transform: progress?.left ? 'scaleX(-1)' : 'none',
          });
        }
      }
    }
    const tick = (now: number) => {
      if (now - last >= (motion ? 16 : compact ? 100 : 66)) {
        last = now;
        draw(c, now);
      }
      if (!reduce || motion) raf = requestAnimationFrame(tick);
    };
    tick(performance.now());
    return () => cancelAnimationFrame(raf);
  }, [recipe, world, active, atmosphere, portraitOnly, gpu, compact, motion, reduce, bytes]);
  return (
    <div
      className="scene"
      onClick={(e) => {
        if (state.busy || draft || compact) return;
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
      {bytes && bytes !== bad && (
        <div ref={layer} className="actor" style={{ visibility: gpu ? 'visible' : 'hidden' }}>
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
    </div>
  );
}
