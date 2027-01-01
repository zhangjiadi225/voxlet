import { extent } from './view.mjs';

// Optional cue for an unlabelled rigid figure. A brim makes width and normal
// profiles agree too early. Seek an independent topology: one central patch
// and two smaller distal patches of the *same* glTF primitive above a broad
// trunk. No palette, joint names, absolute units or fixed front axis.
export function appearanceSupport(islands, b, prior) {
  const z = (p) => (b.high - p.pos[2]) / b.height;
  const groups = (islands ?? [])
    .filter((g) => g.points.length >= 20)
    .map((g) => {
      const box = extent(g.points);
      const x = (box.center_x - b.center_x) / b.height,
        y = (box.center_y - b.center_y) / b.height;
      return {
        ...g,
        x,
        y,
        reach: Math.hypot(x, y),
        top: (b.high - box.high) / b.height,
        end: (b.high - box.low) / b.height,
        width: Math.min(box.width, box.depth) / b.height,
        span: Math.max(box.width, box.depth) / b.height,
      };
    });
  const matches = [];
  for (const face of groups) {
    if (
      face.reach > 0.1 ||
      face.width < 0.15 ||
      face.top > prior ||
      face.end < prior + 0.04 ||
      face.end > 0.65 ||
      face.end - face.top < 0.09 ||
      face.end - face.top > 0.35
    )
      continue;
    const hands = groups.filter(
      (g) =>
        g.part === face.part &&
        g.primitive === face.primitive &&
        g.reach > face.span &&
        g.span < 0.75 * face.width &&
        g.top >= face.end &&
        g.end <= 0.8,
    );
    if (hands.length !== 2) continue;
    const [a, c] = hands;
    if (
      Math.abs(a.end - c.end) > 0.07 ||
      Math.hypot(a.x + c.x - 2 * face.x, a.y + c.y - 2 * face.y) > 0.25 * (a.reach + c.reach)
    )
      continue;
    const centered = (g) => Math.hypot(g.x - face.x, g.y - face.y) < 0.4 * face.width;
    const trunk = groups.filter(
      (g) =>
        centered(g) &&
        g.width >= face.width &&
        Math.abs(g.top - face.end) < 0.04 &&
        g.end > Math.max(a.end, c.end) + 0.07,
    );
    if (trunk.length !== 1) continue;
    // Bound any lower rim by the starts of both distal patches. This keeps
    // them out of the head band even if a beard extends below a raised hand.
    const limit = Math.min(a.top, c.top, face.end + 0.04);
    const rims = groups.filter(
      (g) =>
        g !== face &&
        centered(g) &&
        g.width >= 0.7 * face.width &&
        g.top < face.end &&
        g.end > face.end &&
        g.end - face.end < 0.04,
    );
    if (!rims.length) continue;
    const points = rims.flatMap((g) => g.points).filter((p) => z(p) < limit && z(p) > face.end);
    if (!points.length) continue;
    const pin = points.reduce((p, q) => (z(p) > z(q) ? p : q));
    matches.push({
      id: pin.id,
      t: z(pin),
      part: face.part,
      primitive: face.primitive,
      face: face.root,
      distal: hands.map((g) => g.root),
      face_end: face.end,
      trunk_top: trunk[0].top,
      limit,
    });
  }
  return matches.length === 1 ? matches[0] : undefined;
}
