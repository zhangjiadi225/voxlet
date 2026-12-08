type TickSubscriber = (nowMs: number, fps: number) => void;

class SharedRafScheduler {
  private subscribers = new Set<TickSubscriber>();
  private rafId: number | null = null;
  private lastMs = 0;
  private fpsAccum = 0;
  private fpsFrames = 0;
  private currentFps = 60;
  private listeningVisibility = false;

  private ensureVisibilityListener(): void {
    if (this.listeningVisibility || typeof document === 'undefined') return;
    this.listeningVisibility = true;
    document.addEventListener('visibilitychange', () => {
      if (document.hidden) {
        this.stop();
      } else if (this.subscribers.size > 0) {
        this.start();
      }
    });
  }

  private tick = (nowMs: number): void => {
    if (this.subscribers.size === 0 || (typeof document !== 'undefined' && document.hidden)) {
      this.rafId = null;
      return;
    }
    const dt = this.lastMs > 0 ? Math.min(0.05, (nowMs - this.lastMs) / 1000) : 0.016;
    this.lastMs = nowMs;
    this.fpsFrames++;
    this.fpsAccum += dt;
    if (this.fpsAccum >= 0.45) {
      this.currentFps = Math.max(1, Math.round(this.fpsFrames / this.fpsAccum));
      this.fpsFrames = 0;
      this.fpsAccum = 0;
    }

    this.subscribers.forEach((fn) => {
      try {
        fn(nowMs, this.currentFps);
      } catch {
        // Isolate callback failures
      }
    });

    this.rafId = requestAnimationFrame(this.tick);
  };

  private start(): void {
    if (this.rafId !== null || typeof requestAnimationFrame === 'undefined') return;
    if (typeof document !== 'undefined' && document.hidden) return;
    this.lastMs = performance.now();
    this.rafId = requestAnimationFrame(this.tick);
  }

  private stop(): void {
    if (this.rafId !== null && typeof cancelAnimationFrame !== 'undefined') {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  public subscribe(fn: TickSubscriber): () => void {
    this.ensureVisibilityListener();
    this.subscribers.add(fn);
    this.start();
    return () => {
      this.subscribers.delete(fn);
      if (this.subscribers.size === 0) this.stop();
    };
  }
}

export const sharedScheduler = new SharedRafScheduler();
