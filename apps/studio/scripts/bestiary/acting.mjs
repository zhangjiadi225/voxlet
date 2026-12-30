// These contacts drive both the wrists and the loose notes in perform.mjs.
export const strikes = [.125, .33, .58, .775];
const wave = p => Math.sin(p * Math.PI * 2);
const pulse = (p, peak, width) => {
  const x = Math.min(1, Math.abs(p - peak) / width);
  return .5 + .5 * Math.cos(Math.PI * x);
};

// The first gesture leads the look, the second overshoots it. Angles are
// clockwise in drawing space. Flukes and feathers follow the torso in time.
function signature(id, p) {
  const flick = pulse(p, .34, .08) - .5 * pulse(p, .43, .08);
  const listen = pulse(p, .48, .235);
  switch (id) {
    case 'jiuwei':
      return { tail: 6 * wave(p - .13) + 4 * listen, ear: -19 * flick, turn: -5 * listen };
    case 'huodou':
      return { tail: 12 * wave(3*p) * (.34 + .66*listen), ear: 17 * flick - 3 * wave(2*p - .12), turn: 6 * listen };
    case 'feifei':
      return { tail: 8 * wave(p + .08), ear: -13 * flick + 10 * pulse(p, .78, .05), turn: 8 * listen };
    case 'baize':
      return { tail: 9 * wave(2*p - .2), ear: 10 * flick, turn: 4 * pulse(p, .32, .16) - 5 * pulse(p, .62, .2) };
    case 'yinglong':
      return { tail: 10 * wave(2*p - .18), wing: 11 * wave(3*p) + 7 * listen, turn: -5 * listen };
    case 'bifang':
      return { tail: 11 * wave(2*p), ear: 14 * flick + 5 * wave(p - .15), turn: 8 * listen };
    case 'danfeng':
      return { tail: 9 * wave(p - .04) + 6 * listen, ear: -12 * wave(2*p - .18), turn: -6 * listen };
    case 'feiyi':
      return { tail: 12 * wave(p + .35), ear: 9 * wave(2*p), turn: 7 * wave(p - .1) };
    case 'dijiang':
      return { wing: 17 * wave(3*p) + 9 * listen, ear: 13 * wave(3*p - .14), turn: -4 * listen };
    case 'kun':
      return { tail: 17 * wave(2*p + .1), wing: 14 * wave(2*p - .3), turn: -4 * wave(p) };
  }
}

export function pose(id, action, p) {
  const { tail = 0, wing = 0, ear = 0, turn } = signature(id, p);
  const breath = wave(p - .1), look = wave(p);
  const blink = p >= .625 && p < .704;
  const base = { sheet: 0, lean: 0, lift: 0, jump: 0, turn: 0, tail, ear, wing };
  switch (action) {
    case 'idle': {
      const balance = id === 'bifang' ? 3.5 : id === 'feiyi' ? 5 : 1.55;
      return { ...base, turn, blink, lean: balance * look,
        jump: id === 'kun' ? 4 * breath : 0, lift: 1.6 + 2.1 * breath - 2 * pulse(p, .64, .13) };
    }
    case 'thinking':
      return { ...base, sheet: 6, lean: -2 * look, lift: 1 + 2 * breath,
        turn: 6 * wave(p + .13) - 3, chin: 2.4 * wave(2*p - .18) };
    case 'working': {
      // Four strokes in two unequal pairs, with a little lift between words.
      const near = pulse(p, strikes[0], .115) + pulse(p, strikes[2], .115);
      const far = pulse(p, strikes[1], .11) + pulse(p, strikes[3], .115);
      const tapping = near + far;
      return { ...base, lean: 1.6 * wave(2*p), lift: 1.8 * wave(2*p - .2) - 1.6 * tapping,
        turn: 3.2 * tapping - 2 * pulse(p, .9, .12), hands: [near, far] };
    }
    case 'talking': {
      // A short call, answer and longer closing vowel. Let the head lead the beak.
      const a = pulse(p, .15, .122), b = pulse(p, .365, .12), c = pulse(p, .69, .19);
      return { ...base, blink: p >= .79 && p < .875, mouth: a + .56 * b + c,
        lean: 2 * a - 2 * c, turn: 1.5 + 4 * b - 5 * c + 2 * look,
        lift: 2.5 * pulse(p, .09, .1) - 1.8 * b + 4 * pulse(p, .62, .16) };
    }
    case 'celebrate': {
      const flight = (p - .208) / .5;
      const spring = pulse(p, .125, .115), land = pulse(p, .76, .11);
      if (flight >= 0 && flight < 1) {
        const swing = wave(flight - .1);
        return { ...base, sheet: 13, jump: 17 * 4 * flight * (1 - flight),
          lift: -4 + 6 * Math.sin(flight * Math.PI), lean: 2 * swing,
          wing: -16 + 24 * Math.sin(flight * Math.PI), turn: -5 * swing };
      }
      // The hound bows on all four paws, then lands on its front pair.
      const sheet = id === 'huodou' ? 15 : 0;
      return { ...base, sheet, lean: sheet ? 5 * spring : 0, lift: -7 * spring - 6.5 * land + 2 * pulse(p, .9, .077),
        turn: -1.6 + 5 * spring + 4 * land, blink: land > .4, mouth: .65 * pulse(p, .81, .16) };
    }
    case 'error': {
      const jolt = pulse(p, .23, .14), hold = pulse(p, .44, .33);
      const shake = wave(5*p + .05) * hold;
      return { ...base, lift: 1.2 * look + 6 * jolt - 4.2 * pulse(p, .105, .082) - 3 * pulse(p, .71, .12),
        lean: -6 * jolt + 3.4 * shake, turn: .6 - 1.3 * look - 8 * jolt + 5 * shake + 3 * pulse(p, .76, .14),
        ear: 21 * jolt - 12 * hold, tail: 8 * jolt - 8 * hold + 3 * look,
        blink: p >= .68 && p < .8, mouth: Math.max(jolt, hold), surprised: true };
    }
    case 'sleep':
      return { ...base, sheet: 16, lift: 1.8 + 1.8 * breath, lean: -.95 * look, turn: 2.5 * look,
        back: 2.8 * wave(p + .04), ear: 8 * pulse(p, .72, .09), tail: .3 * tail };
  }
}
