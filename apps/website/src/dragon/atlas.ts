export type Vec = [number,number,number];

// All coordinates reference the original 1536×1024 D sheet. Both poses
// supply painted panels, no previous render is ever used as input.
export class Atlas {
  private data: Uint8ClampedArray;
  constructor(sheet: HTMLImageElement) {
    const canvas = document.createElement('canvas');
    canvas.width = 1536;
    canvas.height = 1024;
    const c = canvas.getContext('2d')!;
    c.drawImage(sheet, 0, 0, canvas.width, canvas.height);
    this.data = c.getImageData(0, 0, canvas.width, canvas.height).data;
  }

  at(x: number, y: number) {
    const i = 4 * (1536 * Math.round(y) + Math.round(x));
    return (this.data[i] << 16) | (this.data[i+1] << 8) | this.data[i+2];
  }
}

export function blend(a: number, b: number, t: number) {
  t = Math.max(0, Math.min(1, t));
  const channel = (n: number) => Math.round((a >> n & 255) * (1-t) + (b >> n & 255) * t);
  return channel(16) * 65536 + channel(8) * 256 + channel(0);
}
