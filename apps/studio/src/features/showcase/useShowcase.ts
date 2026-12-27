import { useCallback, useEffect, useRef, useState } from 'react';
import type { LiveShowcase } from '../../registries';
import { useI18n } from '../../shared';
import { createLiveRun, type Showcase } from './run';

export function useShowcase(setTour: (playing: boolean) => void, status: (text: string) => void) {
  const { tr } = useI18n();
  const translate = useRef(tr);
  translate.current = tr;
  const [activeShowcase, setActive] = useState<LiveShowcase | null>(null);
  const [showcaseCaption, setCaption] = useState('');
  const running = useRef<{ id: LiveShowcase; cancel: () => void } | null>(null);

  const stopShowcase = useCallback(() => {
    const run = running.current;
    if (!run) return;
    running.current = null;
    run.cancel();
    if (run.id === 'hd2d') setTour(false);
    setActive(null);
    setCaption('');
  }, [setTour]);

  useEffect(() => stopShowcase, [stopShowcase]);

  const beginShowcase = useCallback((id: LiveShowcase): Showcase => {
    stopShowcase();
    const run = createLiveRun();
    running.current = { id, cancel: run.cancel };
    setActive(id);
    return {
      after: run.after,
      frame: run.frame,
      tr: (en: string, zh: string) => translate.current(en, zh),
      caption: setCaption,
      finish: (message: string) => {
        stopShowcase();
        status('Showcase complete · ' + message);
      },
    };
  }, [status, stopShowcase]);

  return { activeShowcase, showcaseCaption, beginShowcase, stopShowcase };
}
