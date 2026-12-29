import { useEffect, useMemo, useState } from 'react';
import type { Desktop, Snapshot } from '../world/runtime.ts';
import type { Mood } from '../world/schema.ts';
import { profileFor } from '../creation/courier.ts';
import { Life, night } from './index.ts';
import { dailyStore } from './storage.ts';
import { residentOptions, type Stop } from './resident.ts';

export function useDaily(desktop: Desktop, state: Snapshot, enabled: boolean) {
  const { book } = state;
  // An empty world has a fresh unsaved ID on every launch. The dragon
  // belongs to this installation and must survive the first saved note.
  const profile = profileFor(book.world, book.id);
  const life = useMemo(() => new Life(profile, dailyStore, enabled), [profile]);
  useEffect(() => {
    void life.open();
    desktop.daily = () => life.publicState();
    const visibility = () => life.progress(Date.now(), !document.hidden);
    document.addEventListener('visibilitychange', visibility);
    return () => {
      desktop.daily = undefined;
      document.removeEventListener('visibilitychange', visibility);
      life.cancel();
    };
  }, [life, desktop]);
  useEffect(() => life.setEnabled(enabled, Date.now()), [life, enabled]);
  return life;
}

type Frame = { book: Snapshot['book']; step: Stop; start: number; presented?: (ok: boolean) => void };

// An excursion is a rendering overlay. Inputs and external observations
// continue to address the accepted book and never a transient destination.
export function useResident(life: Life, state: Snapshot, compact: boolean, paused: boolean, signal?: Mood) {
  const [frame, show] = useState<Frame>();
  const { book, busy, draft, performance: performanceRequest, atmosphere } = state;
  const w = book.world;
  const free =
    !!(w.resident || w.creation) &&
    life.enabled &&
    !paused &&
    !busy &&
    !draft &&
    !w.using &&
    !performanceRequest &&
    !signal &&
    !atmosphere.mood;
  useEffect(() => {
    if (!free) return;
    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    let timer: ReturnType<typeof setTimeout>;
    const later = (fn: () => void, ms: number) => {
      timer = setTimeout(fn, ms);
    };
    const stop = () => {
      clearTimeout(timer);
      show(undefined);
      life.cancel();
    };
    const pick = () => {
      if (!life.ready) {
        later(pick, 1000);
        return;
      }
      const now = Date.now();
      const options = residentOptions(book, compact, life.state);
      const personality = w.resident?.personality;
      const mood =
        personality === 'playful'
          ? 'happy'
          : personality === 'curious'
            ? 'think'
            : personality
              ? 'quiet'
              : undefined;
      const intent = life.decide(now, book.notes, [...options.keys()], mood, w.creation?.behavior);
      const activity = intent && options.get(intent.action);
      if (!intent || !activity) {
        later(pick, 15000);
        return;
      }
      life.begin(intent, now);
      let index = 0;
      const advance = () => {
        const step = activity.steps[index++];
        if (!step) {
          life.finish(Date.now(), activity.place);
          show(undefined);
          later(pick, life.next ? 2300 : 9000 + Math.random() * 8000);
          return;
        }
        const finish = () => {
          const now = Date.now();
          if (intent.reason === 'night' && !step.walk && night(now)) {
            life.heartbeat(now);
            later(finish, 30000);
          } else advance();
        };
        // A different authored room may still be compiling. Count its hold
        // only after the actual stage has drawn, never on a failed load.
        let started = false;
        const presented = (ok: boolean) => {
          if (!ok) {
            stop();
            return;
          }
          if (started) return;
          started = true;
          if (!step.walk && intent.action === 'sleep') life.asleep(Date.now());
          later(finish, step.ms);
        };
        show({ book, step, start: performance.now(), presented: w.creation ? presented : undefined });
        if (!w.creation) presented(true);
      };
      advance();
    };
    const resume = () => {
      stop();
      if (!reduced.matches && !document.hidden) later(pick, 6000);
    };
    resume();
    document.addEventListener('visibilitychange', resume);
    reduced.addEventListener('change', resume);
    return () => {
      stop();
      document.removeEventListener('visibilitychange', resume);
      reduced.removeEventListener('change', resume);
    };
  }, [life, free, book, compact, w]);
  const current = free && frame?.book === book ? frame : undefined;
  return useMemo(() => {
    if (!current) return { scene: state, pose: signal, away: false };
    const { step, start } = current;
    const motion = step.walk ? { walk: step.walk, world: step.world, start } : undefined;
    const scene = { ...state, book: { ...book, world: step.world }, motion };
    return { scene, pose: step.pose, away: step.world.here !== w.here, onPresented: current.presented };
  }, [current, book, w, state, signal]);
}
