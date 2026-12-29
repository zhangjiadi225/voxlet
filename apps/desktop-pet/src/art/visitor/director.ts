import { isAction, type Action } from './actions.ts';
import { length, sleepDescent } from './timing.ts';
import { advance, bounds, clamp, grounded, route, type Space, type Stop } from './travel.ts';
import { invited, moodAction, night, type Intent, type Life } from '../../life/index.ts';
import type { Mood, Note } from '../../world/schema.ts';
import type { Snapshot } from '../../world/runtime.ts';
import type { Creation } from '../../creation/schema.ts';

type Input = {
  now: number;
  notes: Note[];
  behavior?: Creation['behavior'];
  mood: Mood;
  request?: Snapshot['performance'];
  tap: boolean;
  over: boolean;
  pointer?: number;
  target?: number;
  space: Space;
};

// An intention may span several physical states. Only the last arrival
// completes it. An interruption starts at the current point, never the goal.
export class Director {
  clip: Action = 'idle';
  time = 0;
  span = 0;
  x = 0;
  y = 0;
  left = false;
  carrying = false;
  dropping = false;
  sequence = 0;
  wakeOffset = 0;
  private from = { x: 0, y: 0 };
  private stop?: Stop;
  private path: Stop[] = [];
  private lastRequest?: Input['request'];
  private mood: Mood = 'idle';
  private tapped = false;
  private repeatTap = 0;
  private wait = 3400;
  private hoverTime = 0;
  private reacted = false;
  private automatic = false;
  private nightRest = false;
  private life: Life;

  constructor(life: Life) {
    this.life = life;
  }

  get visibleClip() {
    return this.carrying ? 'carry' : this.dropping ? 'drop' : this.clip;
  }
  get chasing() {
    return this.clip === 'chase';
  }
  get phase() {
    return this.span ? clamp(this.time / this.span) : 0;
  }
  get peeking() {
    return this.clip === 'peek' && this.time >= 500;
  }

  private next() {
    this.from = { x: this.x, y: this.y };
    this.stop = this.path.shift();
    this.clip = this.stop?.clip ?? 'idle';
    this.time = 0;
    this.span = this.stop?.ms ?? 0;
    this.sequence++;
    this.wakeOffset = 0;
    this.dropping = false;
    if (this.stop && Math.abs(this.stop.x - this.x) > 1) this.left = this.stop.x < this.x;
  }
  // A user drag, monitor change or explicit recall invalidates the path.
  place(x: number, y: number) {
    this.carrying = false;
    this.x = x;
    this.y = y;
    this.life.cancel();
    this.path = [];
    this.next();
    this.wait = 4800;
  }
  lift() {
    this.place(this.x, this.y);
    this.carrying = true;
  }
  drop(space: Space) {
    if (!this.carrying) return;
    this.carrying = false;
    const b = bounds(space);
    this.path = [{ clip: 'rise', x: clamp(this.x, -b.x, b.x), y: clamp(this.y, -b.y, b.y), ms: 780 }];
    this.next();
    this.dropping = true;
    this.reacted = true;
  }
  private start(intent: Intent, input: Input) {
    const { action } = intent;
    const sleeping = this.clip === 'sleep';
    const wakeOffset = sleeping ? Math.round(length.wake * (1 - clamp(this.time / sleepDescent))) : 0;
    this.life.begin(intent, input.now);
    this.automatic = intent.source === 'self';
    this.nightRest = intent.reason === 'night';
    this.wait = intent.then ? 950 : 4200 + Math.random() * 5400;
    this.path = route(action, this, input.space);
    if (grounded(action) && ['sleep', 'sit', 'cuddle', 'perch', 'daydream', 'swing'].includes(this.clip)) {
      this.path.unshift({ clip: 'rise', x: this.x, y: this.y, ms: 480 });
    }
    const last = this.path.at(-1) ?? this;
    if (!grounded(action) && !['idle', 'fly', 'hover', 'peek', 'return'].includes(action)) {
      if (action === 'reach' || action === 'chase') this.left = (input.pointer ?? this.x + 1) < this.x;
      // Wake reverses the descent. An interruption while still standing
      // must never drop her into the fully curled pose for a frame.
      const clip = action === 'wake' && !sleeping ? 'stretch' : action;
      this.path.push({ clip, x: last.x, y: last.y, ms: length[clip] });
      if (action === 'chase') this.path.push({ clip: 'reach', x: last.x, y: last.y, ms: length.reach });
    }
    this.next();
    if (this.clip === 'wake' && wakeOffset > 0) this.time = this.wakeOffset = wakeOffset;
  }
  still(request: Input['request'], tap: boolean) {
    this.lastRequest = request;
    this.place(this.x, this.y);
    const action = !tap && request && isAction(request.action) ? request.action : 'idle';
    this.clip =
      action === 'chase'
        ? 'reach'
        : ['peek', 'return', 'spin', 'walk', 'run', 'glance', 'fly', 'hover'].includes(action)
          ? 'idle'
          : action;
    this.span = length[this.clip];
    this.time = this.span * (this.clip === 'sleep' ? 0.75 : 0.51);
  }

  tick(dt: number, input: Input) {
    const { mood, request, tap, pointer, over, now, space } = input;
    const life = this.life;
    life.heartbeat(now);
    if (this.carrying) return;
    this.time += dt;
    this.repeatTap -= dt;
    this.hoverTime = over ? this.hoverTime + dt : 0;
    if (!over) this.reacted = false;
    const signal = this.mood !== mood;
    this.mood = mood;
    const pet = tap && !this.tapped;
    this.tapped = tap;
    const requested = request !== this.lastRequest;
    this.lastRequest = request;
    if (pet) {
      this.reacted = true;
      this.start(
        invited(this.clip === 'sleep' ? 'wake' : this.repeatTap > 0 ? 'shy' : 'idle', 'touch'),
        input
      );
      this.repeatTap = 3800;
      return;
    }
    if (requested && request && isAction(request.action)) {
      this.start(invited(request.action, request.fromMenu ? 'menu' : 'agent'), input);
      this.reacted = true;
      return;
    }
    if (this.automatic && !life.enabled) {
      this.start(invited('idle', 'touch'), input);
      return;
    }
    const response = moodAction(mood);
    if (signal && response && !tap) {
      this.start(invited(response, 'signal'), input);
      return;
    }
    if (this.clip === 'sleep') {
      if (this.time >= sleepDescent) life.asleep(now);
      if (over && this.automatic) {
        if (this.time >= length.sleep) life.finish(now);
        this.start(invited('wake', 'touch'), input);
        return;
      }
      if (this.time >= length.sleep) {
        const source = life.active?.source;
        if (this.nightRest && night(now)) return;
        if (life.active?.reason === 'tired' && this.time < 30000) return;
        life.finish(now);
        this.start(
          {
            action: 'wake',
            source: source === 'agent' || source === 'signal' ? source : 'self',
            reason: 'follow',
          },
          input
        );
      }
      return;
    }
    if (this.stop) {
      if (this.chasing) {
        const limit = bounds(space).x;
        const gap = clamp(input.target ?? pointer ?? this.x, -limit, limit) - this.x;
        if (Math.abs(gap) > 8) this.left = gap < 0;
        this.x += clamp(gap, -dt * 0.22, dt * 0.22);
        if (this.time > 360 && Math.abs(gap) < 8) this.time = this.span;
        this.path[0].x = this.x;
      } else {
        const step = advance(this.from, this.stop, this.time, space);
        this.x = step.x;
        this.y = step.y;
      }
      if (this.time >= this.span) {
        if (!this.path.length) life.finish(now);
        this.next();
      }
      return;
    }
    if (tap || this.time < 1350) return;
    if (over) {
      if (!this.reacted && this.hoverTime > 540 && pointer !== undefined) {
        this.reacted = true;
        this.start(
          invited(
            life.enabled && Math.abs(pointer - this.x) > space.size * 0.23 ? 'chase' : 'reach',
            'touch'
          ),
          input
        );
      }
      return;
    }
    if (!life.enabled || !life.ready) return;
    this.wait -= dt;
    if (this.wait <= 0) {
      const intent = life.decide(now, input.notes, undefined, mood, input.behavior);
      if (intent) this.start(intent, input);
      else this.wait = 6000;
    }
  }
}
