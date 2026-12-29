// Numbering follows the artist's 3 x 3 sheets, left to right, top to bottom.
// Holds in milliseconds. Repeating a drawing does not duplicate its texture.
const sheet = (row: number) => (cell: number, ms: number) => ({ frame: row * 9 + cell - 1, ms });
const day = sheet(0);
const play = sheet(1);
const touch = sheet(2);
const book = sheet(3);
const dusk = sheet(4);
const rise = sheet(5);
const step = sheet(6);

const openBook = [book(1, 190), book(2, 320), book(3, 160), book(4, 530)];
const closeBook = [book(3, 135), book(2, 170), book(9, 530), book(1, 180)];
const turnPage = [book(5, 480), book(6, 200), book(4, 620)];
const swings = [touch(7, 130), touch(8, 320), touch(7, 130), touch(9, 320)];
const liftLamp = [dusk(1, 340), dusk(2, 290), dusk(3, 910)];
const blow = [dusk(4, 470), dusk(5, 600), dusk(6, 430)];
const up = [rise(1, 185), rise(2, 155), rise(3, 290)];
const down = [rise(3, 170), rise(2, 145), rise(1, 195)];
const twirl = [rise(7, 100), rise(8, 120), rise(9, 100), rise(3, 135)];
const jump = [rise(4, 190), rise(5, 95), rise(6, 245), rise(5, 90), rise(4, 130), rise(3, 210)];

export const clips = {
  idle: [day(1, 900)],
  ribbon: [day(1, 185), day(2, 300), day(3, 460), day(2, 140), day(3, 260), day(2, 380), day(1, 225)],
  cuddle: [day(4, 340), day(5, 790), day(6, 1220), day(5, 600), day(4, 270)],
  stretch: [day(1, 140), day(3, 190), day(7, 610), day(8, 570), day(7, 190), day(3, 180), day(1, 180)],
  yawn: [day(1, 180), day(9, 970), dusk(7, 550), day(1, 170)],
  swing: [...swings, ...swings, ...swings, touch(7, 390)],
  tail: [play(1, 395), play(2, 270), play(3, 530), play(2, 220), play(3, 520), play(2, 300), play(1, 265)],
  stars: [play(4, 470), play(5, 760), play(4, 300), play(6, 980), play(4, 450), play(5, 540), play(4, 260)],
  daydream: [play(7, 250), play(8, 1020), play(9, 1480), play(8, 880), play(7, 255)],
  reach: [touch(1, 160), touch(2, 185), touch(3, 440), touch(2, 140), touch(1, 175)],
  shy: [touch(4, 170), touch(5, 535), touch(6, 415), touch(5, 180), touch(6, 515), touch(4, 230)],
  read: [...openBook, ...turnPage, book(5, 660), book(4, 400), ...turnPage, ...closeBook],
  think: [...openBook, book(8, 590), book(7, 970), book(8, 710), ...turnPage, ...closeBook],
  lantern: [...liftLamp, dusk(2, 330), dusk(1, 510)],
  blow: [...liftLamp, ...blow, dusk(7, 640)],
  sleep: [...liftLamp, ...blow, dusk(7, 510), dusk(8, 780), dusk(9, 6250)],
  wake: [dusk(8, 460), dusk(7, 500), day(9, 445), day(7, 395), day(8, 355), day(1, 190)],
  rise: up,
  walk: [
    step(2, 110),
    step(3, 100),
    step(4, 110),
    step(5, 100),
    step(6, 110),
    step(7, 100),
    step(8, 110),
    step(9, 100),
  ],
  stand: [step(1, 330)],
  sit: down,
  jump: [...up, ...jump, ...down],
  spin: [...up, ...twirl, ...twirl, ...down],
  celebrate: [...up, ...twirl, ...jump, ...down],
  perch: [play(7, 220), play(8, 1360), play(9, 810), play(8, 950), play(7, 230)],
};
export type Clip = keyof typeof clips;
export const duration = (clip: Clip) => clips[clip].reduce((total, beat) => total + beat.ms, 0);
