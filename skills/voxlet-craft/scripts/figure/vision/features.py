"""Corroborate neural landmarks using paired ink and horizontal boundaries."""
import cv2 as cv
import numpy as np
from contrast import contrast_pair
from face_cues import cheek_arc, enclosing_eyes


def pupil_pair(bgr, alpha, box):
    """Possible homologous spots or enclosed eye interiors, independently of heatmaps."""
    cx, cy, w, h, _ = box
    x0, y0 = max(0, int(cx-.60*w)), max(0, int(cy-.38*h))
    patch = bgr[y0:round(cy+.31*h), x0:round(cx+.60*w)]
    if not patch.size:
        return None
    hh, ww = patch.shape[:2]
    valid = alpha[y0:y0+hh, x0:x0+ww] >= 96
    value = cv.cvtColor(patch, cv.COLOR_BGR2GRAY)
    chroma = cv.cvtColor(patch, cv.COLOR_BGR2HSV)[:, :, 1]
    best = None
    # Work on one threshold at a time so left and right use the same evidence.
    for plane in [value < a for a in (48, 90, 132, 178)] + [chroma > 112, chroma > 164]:
        for mask in (plane, ~plane):
            _, _, stats, centers = cv.connectedComponentsWithStats((mask & valid).astype(np.uint8))
            sides = [[], []]
            for (x, y, width, height, area), (u, v) in zip(stats[1:], centers[1:]):
                if x == 0 or y == 0 or x + width == ww or y + height == hh:
                    continue
                if not (.03*w <= width <= .36*w and .035*w <= height <= .41*w and
                        .40 <= width/height <= 2.25 and area >= .32*width*height):
                    continue
                dx, dy = (x0+u-cx)/w, (y0+v-cy)/h
                if not (.075 <= abs(dx) <= .43 and -.31 < dy < .25):
                    continue
                sides[int(dx > 0)].append((x0+u, y0+v, float(area)))
            left, right = [sorted(s, key=lambda p: -p[2])[:18] for s in sides]
            for x, y, a in left:
                for u, v, b in right:
                    d = (u-x)/w
                    if abs(v-y) > .105*h or not .22 < d < .78 or min(a,b)/max(a,b) < .42:
                        continue
                    # Scores rank alternatives only. Do not interpret as probabilities.
                    energy = (abs(x+u-2*cx)/w * 2 + abs(v-y)/h * 3 +
                              abs((y+v)/2-cy)/h * 1.2 + abs(d-.47)*.7 +
                              abs(a-b)/max(a,b)*.24 + .12*abs(np.log(np.sqrt(a+b)/(.22*w))))
                    if best is None or energy < best[0]:
                        best = (energy, np.array([[x, y], [u, v]]))
    return best


def eye_votes(points, box):
    """An eye pair is one vote. A single high response cannot supply the other eye."""
    cx, cy, w, h, _ = box
    votes = []
    for q in points:
        pair = np.array([q[11:17, :2].mean(0), q[17:23, :2].mean(0)], dtype=float)
        pair = pair[np.argsort(pair[:, 0])]
        dx, dy = pair[1] - pair[0]
        strength = min(q[11:17, 2].mean(), q[17:23, 2].mean())
        if (.18*w < dx < .84*w and abs(dy) < .38*dx and
                abs(pair[:, 1].mean()-cy) < .40*h and strength >= .23):
            votes.append(pair)
    if not votes:
        return None, None
    median = np.median(votes, axis=0)
    spread = float(np.median(np.linalg.norm(votes - median, axis=2))/w) if len(votes) > 1 else None
    return median, spread


def masked_pair(layers, net, spots):
    """Use the visible bounds of two corroborated, separately clipped irises."""
    masks = {l["part"]: l["bounds"] for l in layers if l["bounds"] and not l["mask"]}
    if len(masks) < 2 or net is None or spots is None or spots[0] >= .60:
        return None
    gap = net[1, 0]-net[0, 0]
    # Resolve a dominant overlapping consumer per mask. A glint or detail
    # inside the same iris must not provide a second independent vote.
    regions = {}
    for layer in layers:
        name, box = layer["mask"], layer["bounds"]
        if name not in masks or layer["mask_only"] or not box:
            continue
        lo = np.maximum(box[:2], masks[name][:2])
        hi = np.minimum(box[2:], masks[name][2:])
        size = hi-lo
        if min(size) < .12*gap or max(size) > .8*gap:
            continue
        area = int(np.prod(size))
        if name not in regions or area > regions[name][0]:
            regions[name] = area, (lo+hi-1)/2
    pair = []
    for neural, ink in zip(net, spots[1]):
        hits = [(area, center) for area, center in regions.values()
                if max(np.linalg.norm(center-neural), np.linalg.norm(center-ink)) < .24*gap]
        if len(hits) != 1:
            return None
        pair.append(hits[0])
    (a, left), (b, right) = pair
    if min(a,b) >= .55*max(a,b):
        return np.array([left, right])
    return None


def eyes(points, box, bgr, alpha, layers=()):
    net, spread = eye_votes(points, box)
    spots = pupil_pair(bgr, alpha, box)
    contrast = contrast_pair(bgr, alpha, box)
    diagnostics = dict(heatmap_pair=None if net is None else net.tolist(), spread=spread,
                       spot_cost=None if spots is None else float(spots[0]),
                       spots=None if spots is None else spots[1].tolist(),
                       contrast=None if contrast is None else dict(cost=contrast[0],
                           pair=contrast[1].tolist(), kind=contrast[2]))
    # Eyelashes can win a contrast search above the actual iris. Only
    # prefer paired clips when both image signals support their positions.
    if len(layers) > 1:
        clipped = masked_pair(layers, net, spots)
        if clipped is not None:
            return clipped, "masked_ink", diagnostics
    # The two bilateral marks below the eyes are often cheeks. Require a
    # compact high-contrast pair for an override. Avoid treating a sparkle
    # as the iris center when the eye outline and the model already agree.
    if contrast and contrast[2] == 'glints' and contrast[0] < .55 and box[4] < .25:
        glints = contrast[1]
        # A wide lower pair may be blush. On a weak box, require the same
        # spatial relationship in another local observation. Resampling
        # can move a small highlight by a pixel without moving the eye.
        for lower in (net, spots[1] if spots else None):
            if (lower is not None and lower[0, 0] < glints[0, 0] < glints[1, 0] < lower[1, 0] and
                    np.min(lower[:, 1]-glints[:, 1]) > .13*box[3]):
                return glints + [0., .025*box[3]], 'glints', diagnostics
    if contrast and contrast[0] < .46:
        cost, pair, kind = contrast
        def matches(q):
            return q is not None and np.max(np.linalg.norm(pair-q, axis=1)) < .09*box[2]
        if kind == 'pupils' and (matches(net) or matches(spots[1] if spots else None)
                                  or (cost < .34 and box[4] < .55) or (net is None and
                                      (spots is None or spots[0] > .60))):
            return pair, 'pupils', diagnostics
        if kind == 'pupils' and box[4] >= .28 and enclosing_eyes(bgr, alpha, net, spots, pair):
            diagnostics['enclosed'] = True
            return pair, 'pupils', diagnostics
    if spots is not None and spots[0] < .60:
        pair = spots[1]
        if net is None or spread is None or np.mean(points[:, 11:23, 2]) < .38:
            return pair, 'paired_ink', diagnostics
        if np.max(np.linalg.norm(net-pair, axis=1)) <= .135*box[2]:
            return .7*pair + .3*net, 'ink_and_heatmaps', diagnostics
    if net is not None and (spread is None or spread < .09):
        return net, 'heatmaps', diagnostics
    return None, 'unknown', diagnostics


def chin(points, box, pair, bgr, alpha):
    cx, cy, w, h, conf = box
    ex, ey = pair.mean(0)
    gap = pair[1, 0]-pair[0, 0]
    candidates = [p[2] for p in points if p[2, 2] >= .22 and
                  abs(p[2, 0]-ex) < .49*gap and .27*gap < p[2, 1]-ey < max(1.95*gap,.9*h)]
    prior = cy + .45*h if (conf > .32 or (conf > .12 and ey < cy) or
                           (conf > .05 and gap > 24 and abs(ey-cy) < h*.12)) else ey + .53*gap
    if candidates:
        prior = np.median(candidates, axis=0)[1].item()
    # Integrate the strongest transverse transition through the face center.
    # Body edges or floating props outside this strip cannot vote for a chin.
    radius = max(1, round(.27*gap))
    x = round(ex)
    lower = max(1, round(ey+.24*gap), round(prior-.51*gap))
    upper = min(len(bgr)-1, round(ey+max(1.85*gap,.9*h)), round(prior+.51*gap))
    if upper <= lower or x-radius < 0 or x+radius >= bgr.shape[1]:
        return None, {}
    pixels = bgr[:, x-radius:x+radius+1].astype(np.float32)
    opacity = alpha[:, x-radius:x+radius+1].astype(np.float32)
    step = max(1, round(gap*.043))
    ys = np.arange(lower, upper+1)
    lo = np.maximum(0, ys-step)
    hi = np.minimum(len(bgr)-1, ys+step)
    edge = np.linalg.norm(pixels[hi]-pixels[lo], axis=2)/380
    edge = np.maximum(edge, np.maximum(0, opacity[lo]-opacity[hi])/255)
    strength = np.mean(edge, axis=1)
    utility = strength - np.abs(ys-prior)/gap*(1.6 if candidates else 1.1)
    peak = int(np.argmax(utility))
    y = float(ys[peak])
    if candidates and abs(y-prior) > .18*gap:
        y = prior
    if candidates:
        y = .65*prior + .35*y
    spread = float(np.std([q[1] for q in candidates]))/gap if len(candidates) > 1 else None
    evidence = dict(heatmap_count=len(candidates), chin_prior=float(prior),
                    edge_y=int(ys[peak]), edge_strength=float(strength[peak]), spread=spread)
    if not candidates and (strength[peak] < .2 or abs(y-prior) > .46*gap):
        return None, evidence
    # A mouth or shirt collar can be the strongest central edge. Only
    # replace that estimate on a detected face with weak central contrast,
    # or on an unverified zero-score seed that still requires review.
    if not candidates and (not conf or (conf >= .28 and strength[peak] < .35)):
        arc = cheek_arc(bgr, pair)
        if arc is not None and (not conf or abs(arc-y) < .35*gap):
            evidence['cheek_arc_y'] = arc
            y = arc
    return [float(ex), y], evidence
