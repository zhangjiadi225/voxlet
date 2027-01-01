// Large re-proportioning across a narrow, isolated neck. Straight lower
// edges and a visible stance have to agree. A ribbon, a broad shoulder,
// hanging hair or several spans at the join invalidate the construction.
export function narrowJoin(rows, { jaw, H, center }) {
  const strips = [];
  for (const { y, spans_at_min: spans } of rows) {
    if (spans.length !== 1) continue;
    const [[left,right]] = spans;
    const width = right-left;
    if (width < .012*H || width > .055*H || Math.abs((right+left)/2-center) > .035*H) continue;
    if (!strips.length || strips.at(-1).at(-1) !== y-1) strips.push([]);
    strips.at(-1).push(y);
  }
  const possible = strips.filter(ys => ys[0] <= jaw && ys.at(-1) >= jaw &&
    ys.length >= Math.max(4,.008*H) && ys.length < .055*H);
  if (possible.length !== 1) return null;
  const [strip] = possible;
  const end = strip.at(-1)+1;
  const wider = y => {
    const spans = rows.find(r => r.y === y)?.spans_at_min;
    return spans?.length === 1 && spans[0][1]-spans[0][0] >= .09*H;
  };
  const margin = Math.round(.014*H);
  return wider(strip[0]-margin) && wider(end+margin) ? end : null;
}

export function bridge(io, m, g) {
  const { base, center, h, H, foot, jaw, achieved, requested } = g;
  if (!g.clipped || achieved-requested < .04*H || m.layers?.length !== 1 ||
      m.evidence?.feet?.source !== 'outer' || foot < .05*H || m.eye_gap*requested/h < 24) return null;
  const stop = base-foot;
  const sides = [[],[]];
  for (const [[x,y],[u,v]] of m.detail?.lines ?? []) {
    const r = (x+u)/2-center;
    if (Math.abs(x-u) > .012*H || Math.abs(r) < .025*H || Math.abs(r) > .18*H ||
        Math.max(y,v) < stop || Math.min(y,v) > stop-.055*H) continue;
    sides[+(r>0)].push({ start: Math.min(y,v), r });
  }
  const [a,b] = sides.map(s => s.sort((l,r) => l.start-r.start)[0]);
  if (!a || !b || Math.abs(a.r+b.r) > .035*H || Math.abs(a.start-b.start) > .025*H) return null;
  const waist = Math.min(a.start,b.start);
  const band = io.profile(io.base,'art',[0,Math.floor(jaw-.07*H),0,Math.ceil(jaw+.07*H)]);
  if (band.mask || band.mask_only || band.mask_consumers.length) return null;
  const neck = narrowJoin(band.source.rows, g);
  if (neck == null || waist-neck < .08*H) return null;
  // Minimize length-weighted strain squared. The straight terminal pair
  // can accept more change than the detailed upper garment. For lengths
  // U and L, e_lower = k * e_upper and U*e_upper + L*e_lower = h-height.
  const U = waist-neck, L = stop-waist;
  const k = 4;
  // Limit the additional length of the straight run to 2.5 times its source.
  const limit = Math.min(.40*h, 2.5*(U/k+L));
  const height = Math.max(requested,h-limit);
  if (achieved-height < .04*H) return null;
  return { goal: { ...g, achieved:height, limit, clipped:height > requested, step_heads:H/height },
    p: { height, bridge:{ neck, waist, k } } };
}

export function bridgeTask({ h, top, jaw, base, foot }, { height, bridge:{ neck, waist, k } }) {
  const stop = base-foot;
  const gain = (h-height)/(waist-neck+k*(stop-waist));
  const stretch = 1+gain;
  const ratio = height/h, chin = top+height;
  // Share some axial strain with the garment width. Ease out below the
  // narrow neck and fix width from the start of the straight edges.
  const width = (1+Math.sqrt(stretch))/2;
  const first = jaw+.22*(waist-jaw);
  const torso = neck+.4*(waist-neck);
  const to = at => chin + (neck-jaw) + (at-neck)*stretch;
  const pin = (id, at, to, s) => ({ id, at, to, scale:[s,1] });
  const stations = [
    pin('before',top-h,top-height,ratio), pin('crown',top,top,ratio),
    pin('chin',jaw,chin,ratio), pin('after',jaw+1,chin+ratio,ratio),
    pin('collar',first,to(first),width), pin('trunk',torso,to(torso),width),
    pin('line',waist,to(waist),1), pin('heel',stop,stop,1),
    { ...pin('sole',base,base,1), rigid_from_previous:true },
  ];
  return { kind:'form', input:{ stations } };
}
