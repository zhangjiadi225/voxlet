/** Browser callbacks belong to a single live demonstration. Saved storyboards use the playback clock. */
export function createLiveRun() {
  const timers: ReturnType<typeof setTimeout>[] = [];
  let animation: number | undefined;
  let stopped = false;

  function after(delayMs: number, play: () => void) {
    if (stopped) return;
    timers.push(setTimeout(() => {
      if (!stopped) play();
    }, delayMs));
  }

  // Only the night tour or the agent panel scroll needs an animation frame.
  function frame(play: FrameRequestCallback) {
    if (stopped) return;
    animation = requestAnimationFrame(now => {
      animation = undefined;
      if (!stopped) play(now);
    });
  }

  function cancel() {
    stopped = true;
    for (const timer of timers) clearTimeout(timer);
    if (animation !== undefined) cancelAnimationFrame(animation);
  }

  return { after, frame, cancel };
}

export type Showcase = Pick<ReturnType<typeof createLiveRun>, 'after' | 'frame'> & {
  tr: (en: string, zh: string) => string;
  caption: (text: string) => void;
  finish: (message: string) => void;
};
