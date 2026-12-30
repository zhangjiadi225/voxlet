import { crc32, deflateSync } from 'node:zlib';

function chunk(name, bytes = Buffer.alloc(0)) {
  const out = Buffer.allocUnsafe(12 + bytes.length);
  out.writeUInt32BE(bytes.length, 0);
  out.write(name, 4, 4, 'ascii');
  bytes.copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, -4)), out.length - 4);
  return out;
}

function start(width, height) {
  if (!Number.isSafeInteger(width) || !Number.isSafeInteger(height) || width <= 0 || height <= 0) {
    throw Error('Invalid RGBA dimensions');
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = 6;
  return [Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header)];
}

function scanlines(width, height, rgba) {
  const pitch = 4 * width;
  if (rgba.length !== height * pitch) throw Error('Invalid RGBA dimensions');
  // PNG Sub filtering, one independent row at a time.
  const rows = Buffer.allocUnsafe((pitch + 1) * height);
  for (let y = 0, src = 0, dst = 0; y < height; y++) {
    rows[dst++] = 1;
    const end = src + pitch;
    for (let i = 0; i < 4; i++) rows[dst++] = rgba[src++];
    for (; src < end; src++) rows[dst++] = rgba[src] - rgba[src - 4];
  }
  return deflateSync(rows, { level: 3 });
}

// A browser transport for straight RGBA8 samples. Keep the same channels,
// including invisible pixels, without a colour or alpha conversion.
export function rgbaPng(width, height, rgba) {
  return Buffer.concat([...start(width, height), chunk('IDAT', scanlines(width, height, rgba)), chunk('IEND')]);
}

// Loop full-canvas APNG frames. Each replaces the previous frame, including
// transparent samples. The first IDAT also works as an ordinary PNG poster.
export function rgbaAnimation(width, height, delaysMs, readFrame) {
  if (!delaysMs.length) throw Error('Missing animation frames');
  const chunks = start(width, height);
  const animation = Buffer.alloc(8);
  animation.writeUInt32BE(delaysMs.length);
  chunks.push(chunk('acTL', animation));
  let sequence = 0;
  for (const [i, ms] of delaysMs.entries()) {
    if (!Number.isInteger(ms) || ms <= 0 || ms > 65535) throw Error('Invalid frame delay');
    const control = Buffer.alloc(26);
    control.writeUInt32BE(sequence++, 0);
    control.writeUInt32BE(width, 4);
    control.writeUInt32BE(height, 8);
    control.writeUInt16BE(ms, 20);
    control.writeUInt16BE(1000, 22);
    chunks.push(chunk('fcTL', control));
    const data = scanlines(width, height, readFrame(i));
    if (i === 0) {
      chunks.push(chunk('IDAT', data));
    } else {
      const index = Buffer.alloc(4);
      index.writeUInt32BE(sequence++);
      chunks.push(chunk('fdAT', Buffer.concat([index, data])));
    }
  }
  return Buffer.concat([...chunks, chunk('IEND')]);
}
