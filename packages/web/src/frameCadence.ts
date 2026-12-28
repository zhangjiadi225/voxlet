/** Measure successful animation-loop intervals, independently of simulation speed and delta clamping. */
export class FrameCadence {
  private start?: number;
  private frames = 0;
  meanMs: number | null = null;

  reset() {
    this.start = undefined;
    this.frames = 0;
    this.meanMs = null;
  }

  sample(now: number): number | undefined {
    if (this.start === undefined) {
      this.start = now;
      return;
    }
    const elapsed = now - this.start;
    this.frames++;
    if (elapsed < 500) return;
    this.meanMs = elapsed / this.frames;
    this.start = now;
    this.frames = 0;
    return Math.round(1000 / this.meanMs);
  }
}
