import type { Mood } from '../../world/schema.ts';
import { glow, type Brush } from '../pixels.ts';
import { expression, portraitSize } from './face.ts';
import { flightProgress, lights, reflection } from './light.ts';

// All contours use the 1254 px painting. Clearance for the horns and for the
// light around the lantern is included in the view, not in the saved world.
export const size = 1344;
const offset = { x: 45, y: 66 };

// The dark folds behind the knee hide the lower edge of the breathing torso.
// The sleeve covers the wrist pivot, so the finger and its light can arc freely.
const seated = new Path2D(
  'M294 942 C302 892 341 855 422 821 L439 817 C507 753 588 745 660 847 L706 854 Q766 755 878 856 L897 843 L892 647 L992 546 H1254 V1254 H356 L364 1110 Q370 1064 406 1043 L406 1013 Q342 1009 305 985 Q295 971 294 942Z'
);
const tail = new Path2D(
  'M0 688 L301 714 Q316 772 381 833 L394 849 L314 934 L310 988 L405 1015 L404 1043 Q370 1065 364 1105 L342 1140 H0Z'
);
const chest = new Path2D(
  'M310 672 L369 635 V653 H436 V633 L476 618 Q545 531 593 542 L632 546 L676 515 Q711 559 745 574 L766 592 Q807 601 839 643 L899 841 L874 875 L684 884 L652 839 C582 745 509 756 440 818 Q355 837 310 754Z'
);
const head = new Path2D(
  'M310 0 H1100 V555 H977 L925 644 L850 637 Q804 601 767 588 L763 571 Q730 566 676 498 Q669 535 632 546 Q559 525 494 610 L455 616 L450 550 L438 492 L424 428 L310 411Z'
);
const collar = new Path2D(
  'M455 650 L481 622 C512 582 534 549 568 550 Q579 537 627 546 L646 542 L656 552 L679 620 L490 680Z'
);
const hand = new Path2D(
  'M280 393 L425 407 L449 524 L451 558 L438 617 L435 673 Q399 715 360 678 L359 641 L280 636Z'
);

const hair = new Path2D(
  'M526 581 Q578 470 661 452 L794 489 Q783 577 810 609 Q799 605 794 603 L769 617 L742 593 L625 597Z'
);
const neck = new Path2D('M674 534 L689 477 L780 531 Q746 566 738 588Z');
const bootShadow = new Path2D('M353 983 L445 997 L439 1053 L378 1080Z');
const lap = new Path2D('M416 864 L440 805 Q546 693 684 828 L710 900 H550Z');

function paint(c: Brush, image: HTMLCanvasElement, cut: Path2D) {
  c.save();
  c.clip(cut);
  c.drawImage(image, 0, 0, portraitSize, portraitSize);
  c.restore();
}

function pivot(c: Brush, x: number, y: number, angle: number) {
  c.translate(x, y);
  c.rotate(angle);
  c.translate(-x, -y);
}

function blink(t: number) {
  const phase = t % 11.6;
  for (const start of [2.1, 6.24, 6.59, 10.2]) {
    const elapsed = phase - start;
    if (elapsed >= 0 && elapsed < 0.2) return Math.min(1, elapsed / 0.057, (0.2 - elapsed) / 0.083);
  }
  return 0;
}

export type Pose = {
  mood: Mood;
  gazeX: number;
  gazeY: number;
  attention: number;
  tap: number;
  reduced: boolean;
};

export function draw(c: Brush, art: HTMLCanvasElement, time: number, pose: Pose) {
  const { mood, gazeX, gazeY, attention, reduced } = pose;
  const t = reduced ? 0 : time;
  const tap = reduced ? Infinity : pose.tap;
  const flight = flightProgress(tap);
  const flash = Math.max(0, 1 - Math.abs(flight - 1.05) * 1.86);
  const happy = mood === 'happy';
  const sleeping = mood === 'sleep' && attention < 0.1;
  const calm = sleeping || mood === 'quiet';
  const breath = Math.sin(t * 1.65 - 0.46) * 0.75 + Math.sin(t * 3.3 + 0.34) * 0.15;
  const lift = tap < 1.15 ? Math.sin((Math.min(1, tap / 0.41) * Math.PI) / 2) * Math.exp(-tap * 2.75) : 0;
  const settle = tap < 1.35 ? Math.sin(tap * 9) * Math.exp(-tap * 3.8) : 0;
  const chestY = reduced ? 0 : -6 * breath - 17 * lift;
  const incline = reduced
    ? 0
    : 0.019 * Math.sin(t * 1.31) + 0.032 * gazeX + 0.014 * gazeY - 0.05 * attention - 0.11 * settle;
  const scale = c.canvas.width / size;
  c.setTransform(scale, 0, 0, scale, 0, 0);
  c.clearRect(0, 0, size, size);
  c.translate(offset.x, offset.y);

  c.save();
  c.translate(576, 1119);
  c.scale(1, 0.145);
  glow(c, 0, 0, 579, '#0b1028ab');
  c.restore();
  reflection(c, t, flash);

  c.save();
  c.fillStyle = '#132530';
  c.fill(bootShadow);
  c.fill(lap);
  const sway = 0.035 * Math.sin(t * 1.74) + 0.018 * Math.sin(t * 2.75) + 0.092 * settle;
  pivot(c, 362, 959, sway);
  paint(c, art, tail);
  c.restore();

  c.save();
  c.translate(0, chestY);
  // Backing behind the chin and ponytail is only revealed while turning.
  const shade = c.createLinearGradient(750, 573, 812, 546);
  shade.addColorStop(0, '#2b2023');
  shade.addColorStop(1, '#75514a');
  c.fillStyle = shade;
  c.fill(hair);
  c.fillStyle = '#a75538';
  c.fill(neck);
  paint(c, art, chest);
  c.save();
  c.translate(0, reduced ? 0 : 4 * gazeY - 3 * attention - 3 * lift);
  pivot(c, 739, 551, incline);
  paint(c, art, head);
  const lids = sleeping || (happy && (reduced || (tap > 0.065 && tap < 0.39))) ? 1 : blink(t);
  expression(c, art, 5 * gazeX, 3.8 * gazeY, lids, happy, calm);
  c.restore();
  paint(c, art, collar);

  c.save();
  const gesture = reduced ? 0 : 0.031 * Math.sin(t * 1.87) - 0.06 * attention - 0.226 * lift + 0.035 * settle;
  pivot(c, 400, 654, gesture);
  paint(c, art, hand);
  const tip = c.getTransform().transformPoint({ x: 400, y: 435 });
  c.restore();
  c.restore();

  paint(c, art, seated);
  const finger = c.getTransform().inverse().transformPoint(tip);
  lights(c, t, flight, flash, finger, sleeping);
}
