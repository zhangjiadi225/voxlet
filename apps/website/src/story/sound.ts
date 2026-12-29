// Short impacts for the offered light and the first landing.
// No audio context until the visitor explicitly switches on sound.
export class GlassSound {
  private context?: AudioContext;
  enabled = false;

  async toggle() {
    if (this.enabled) {
      this.enabled = false;
      await this.context?.suspend();
      return;
    }
    this.context ??= new AudioContext();
    await this.context.resume();
    this.enabled = true;
    this.hit(false);
  }

  hit(inside: boolean) {
    const ctx = this.context;
    if (!ctx || !this.enabled || ctx.state !== 'running') return;
    const t = ctx.currentTime;
    const tone = ctx.createOscillator();
    const envelope = ctx.createGain();
    tone.type = 'triangle';
    tone.frequency.setValueAtTime(inside ? 825 : 1250, t);
    tone.frequency.exponentialRampToValueAtTime(inside ? 395 : 660, t + .035);
    envelope.gain.setValueAtTime(.0001, t);
    envelope.gain.exponentialRampToValueAtTime(.16, t + .002);
    envelope.gain.exponentialRampToValueAtTime(.0001, t + (inside ? .18 : .11));
    tone.connect(envelope).connect(ctx.destination);
    tone.start(t);
    tone.stop(t + .2);
  }

  close() { void this.context?.close(); }
}
