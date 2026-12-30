import type { Brush } from '../pixels.ts';

export const portraitSize = 1254;

// Sockets, iris outlines and the crease under each brow in master coordinates.
// Keep the artist's highlights attached to the iris while looking around.
const eyes = [
  {
    socket: new Path2D('M705 414 C712 386 765 382 776 421 C771 448 754 461 728 451 Q707 442 705 414Z'),
    iris: new Path2D('M719 416 C728 393 759 388 765 413 C771 433 749 464 727 450 Q708 441 719 416Z'),
    skin: new Path2D('M687 391 Q702 371 736 371 Q782 371 790 411 Q790 442 757 461 Q728 467 706 439Z'),
    x: 741,
    y: 422,
    tilt: 0.39,
    side: -1,
  },
  {
    socket: new Path2D('M835 485 C837 456 868 437 897 467 Q900 490 882 500 Q852 514 835 485Z'),
    iris: new Path2D('M837 480 C842 464 865 443 879 461 C892 479 868 511 847 500 Q831 496 837 480Z'),
    skin: new Path2D('M826 481 Q831 443 868 436 Q900 429 923 470 L918 492 Q887 522 851 507 Q833 502 826 481Z'),
    x: 870,
    y: 475,
    tilt: 0.42,
    side: 1,
  },
];

export function expression(
  c: Brush,
  art: HTMLCanvasElement,
  x: number,
  y: number,
  lids: number,
  smile: boolean,
  quiet: boolean
) {
  for (const eye of eyes) {
    if (lids < 1 && Math.abs(x) + Math.abs(y) > 0.5) {
      c.save();
      c.clip(eye.socket);
      const white = c.createLinearGradient(0, eye.y - 30, 0, eye.y + 20);
      white.addColorStop(0, '#c5846e');
      white.addColorStop(1, '#fff1dc');
      c.fillStyle = white;
      c.fill(eye.socket);
      c.translate(x, y);
      c.clip(eye.iris);
      c.drawImage(art, 0, 0, portraitSize, portraitSize);
      c.restore();
    }
    if (!lids) continue;
    c.save();
    c.clip(eye.skin);
    c.translate(eye.x, eye.y);
    c.rotate(eye.tilt);
    c.scale(eye.side, 1);
    const skin = c.createLinearGradient(0, -43, 0, 39);
    skin.addColorStop(0, '#fbae80');
    skin.addColorStop(0.45, '#feb589');
    skin.addColorStop(1, '#fba67c');
    c.fillStyle = skin;
    // Keep both ends of the lid against the eye contour during closure.
    const end = -13 + lids * 17;
    const arc = -50 + lids * (smile ? 35 : 68);
    c.beginPath();
    c.moveTo(-66, -62);
    c.lineTo(66, -62);
    c.lineTo(66, 6);
    c.lineTo(34, end);
    c.bezierCurveTo(18, arc, -18, arc, -34, end);
    c.lineTo(-66, 4);
    c.closePath();
    if (lids > 0.78) c.fillRect(-66, -62, 132, 124);
    else c.fill();
    c.fillStyle = '#361719';
    c.beginPath();
    c.moveTo(-34, end);
    c.bezierCurveTo(-17, arc, 16, arc - 3, 33, end - 3);
    c.lineTo(42, end - 10);
    c.quadraticCurveTo(41, end - 3, 33, end + 3);
    c.bezierCurveTo(14, arc + 7, -16, arc + 7, -34, end);
    c.fill();
    c.restore();
  }
  if (quiet) {
    c.save();
    c.translate(772, 517);
    c.rotate(0.42);
    c.fillStyle = '#fcb68a';
    c.beginPath();
    c.ellipse(0, 0, 36, 23, 0, 0, Math.PI * 2);
    c.fill();
    c.strokeStyle = '#763722';
    c.lineWidth = 3.4;
    c.lineCap = 'round';
    c.beginPath();
    c.moveTo(-16, 0);
    c.quadraticCurveTo(0, 12, 16, -1);
    c.stroke();
    c.restore();
  }
}
