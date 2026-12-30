import type { VoxletEffects, VoxletPixelGridRecipe } from '@voxlet/web/runtime';
import type { Snapshot } from '../world/runtime.ts';
import type { Mood, Weather, World } from '../world/schema.ts';
import { contact, contents, here, occupant, stride } from '../world/space.ts';
import { furniture, interior } from './interior.ts';
import { gate, precipitation, view } from './landscape.ts';
import { glow, oval, ParticleBrush, rect, type Brush } from './pixels.ts';
import { drawResident, type Pose } from './resident.ts';

const styles: Record<Mood, Pose> = {
  idle: 'idle',
  happy: 'happy',
  sleep: 'sleep',
  quiet: 'sit',
  think: 'think',
  read: 'read',
  talk: 'talk',
};

const hex = (n: number) => Math.floor(n).toString(16).padStart(2, '0');

export function portrait(c: Brush, ms: number, known: boolean) {
  for (let j = 0; j < 160; j++) {
    const f = j / 160;
    rect(c, 0, j, 256, 1, '#' + hex(42 + 168 * f) + hex(55 + 85 * f) + hex(89 + 33 * f));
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

export function activity(w: World, mood?: Mood): Pose {
  if (mood) return styles[mood];
  const kind = occupant(w)?.kind;
  if (kind === 'bed') return 'sleep';
  if (kind === 'chair' || kind === 'books') return 'read';
  if (kind === 'plant') return 'water';
  if (kind === 'table') return 'drink';
  if (kind === 'bench' || kind === 'pier') return 'sit';
  return 'idle';
}

export type SceneDrawOptions = {
  world: World;
  recipe?: VoxletPixelGridRecipe;
  active: Pose;
  weather: Weather;
  compact: boolean;
  portraitOnly: boolean;
  drawActor: boolean;
  ms: number;
  now: number;
  motion?: Snapshot['motion'];
};

export type ActorAnchor = { x: number; y: number; scale: number; left: boolean };

/** Renders the ordered desktop companion scene directly into a GPU VoxletEffects batch. */
export function drawScene(batch: VoxletEffects, options: SceneDrawOptions): ActorAnchor | undefined {
  const { world, recipe, active, weather, compact, portraitOnly, drawActor, ms, now, motion } = options;
  batch.clear();
  const c = new ParticleBrush(batch);
  const place = here(world);
  const items = contents(world);
  const target = occupant(world);
  const scale = compact || portraitOnly ? 3 : 1;
  const progress = motion ? stride(motion.walk, now - motion.start) : undefined;
  const door =
    !!motion?.walk.travel && (motion.walk.arriving ? now - motion.start < 380 : !progress?.moving);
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
  if (!recipe) return undefined;
  const x = Math.round(p.x);
  const y = Math.round(p.y);
  if (!target || progress || compact || portraitOnly)
    oval(c, x, y, 11 * scale, 2 * scale, '#281e363f');
  if (drawActor)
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
  return { x, y, scale, left: !!progress?.left };
}
