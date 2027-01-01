"""Extra support hypotheses for touching soles and feet offset from the gaze."""
import cv2 as cv
import numpy as np


def stance_axis(mask, bounds, center):
    """Find the medial axis of lower ink independently of eye position."""
    _, y, _, h = bounds
    bottom = mask[y+round(.82*h):y+h]
    cols = np.nonzero(bottom)[1]
    if not cols.size:
        return None
    axis = float(np.median(cols))
    return axis if abs(axis-center) <= .12*h else None


def closed_pair(mask, rgb, bounds, center):
    """Require two terminal lobes or a widening toe with a leg separator."""
    x, y, w, h = bounds
    if h < 72:
        return None
    last = y+h-1
    start = last+1-round(.18*h)
    ink = mask[start:last+1, x:x+w]
    if not ink.any(axis=1).all():
        return None
    # Work in silhouette coordinates. A table, skirt or border expanding
    # away from the ground is not evidence for a pair of shoes.
    left = np.argmax(ink, axis=1)
    right = w-1-np.argmax(ink[:, ::-1], axis=1)
    n = round(.06*h)
    i = len(left)-n+int(np.argmax((right-left)[-n:]))
    l, r = int(left[i]), int(right[i])
    mid = (l+r)//2
    spread = r-l+1
    if not (.14*h <= spread <= .52*h and abs(mid+x-center) <= .055*h):
        return None
    # Paired support means sufficient breadth on BOTH sides of the axis,
    # similar terminal heights, and a gap in the lower envelope.
    width = int(spread*.38)
    heights = np.where(ink.any(axis=0), np.argmax(ink[::-1], axis=0), len(ink))
    sides = [heights[l:l+width], heights[r+1-width:r+1]]
    z = [float(np.quantile(s, .25)) for s in sides]
    if max(z) > .024*h or any(np.sum(s <= .028*h) < .04*h for s in sides):
        return None
    def output(evidence, stop, length):
        return dict(source=evidence, separation_y=int(stop), paired_rows=int(length),
                    centers=[[float(x+(p+mid)/2), int(last-s.min())] for p,s in zip((l,r),sides)],
                    widths=[spread/2, spread/2])
    # A narrow central valley can survive even when the ankle outlines meet.
    inner = max(1, round(spread*.045))
    depth = np.median(heights[mid-inner:mid+inner+1])-max(z)
    if depth >= .013*h and np.median(right[-n:]-left[-n:]) >= .72*spread:
        return output("twin_tips", last-n+1, depth)
    # A flared base needs a narrower ankle and a center-line separating
    # two similar fabrics above it. Estimate a small row-to-row axis shift.
    k = len(ink)-round(.075*h)
    step = max(1, round(.030*h))
    waist = right[:k]-left[:k]+1
    if len(waist) < step or np.min(np.convolve(waist,np.full(step,1/step),'valid')) > .76*spread:
        return None
    distance = max(2, round(.032*h))
    attempts = []
    for j in range(k):
        c = int((left[j]+right[j])//2)
        if abs(c-mid) > .035*h or right[j]-left[j] < 2*distance+2:
            continue
        line = rgb[start+j, x:x+w].astype(float)
        a, b = line[c-distance], line[c+distance]
        if not ink[j,c-distance:c+distance+1].all() or np.max(np.abs(a-b)) > 38:
            continue
        contrast = np.max(np.abs(line[c-distance:c+distance+1]-(a+b)/2), axis=1)
        indices = np.flatnonzero(contrast > 52)-distance
        if 0 < len(indices) <= distance and abs(np.median(indices)) <= .56*distance:
            attempts.append(j)
    if len(attempts) < max(4, .030*h):
        return None
    return output("ankle_flare", start+k, len(attempts))

def staggered_pair(mask, rgb, bounds, center):
    """Check two separated, similarly painted shoes ending at different levels."""
    _, y, _, h = bounds
    if h < 100:
        return None
    end = y+h
    start = end-round(.14*h)
    count, labels, stats, _ = cv.connectedComponentsWithStats(mask[start:end].astype(np.uint8), connectivity=8)
    # Each foot must extend into the frame from above. A disconnected
    # shadow, a thin staff, or a third support makes this cue ambiguous.
    if count != 3:
        return None
    shoes = []
    for k, (x, top, w, length, area) in enumerate(stats[1:].tolist(), 1):
        last = start+length-1
        if (top or not .05*h <= w <= .245*h or length < .068*h or area < .5*w*length):
            return None
        rows = slice(length-round(.042*h), length)
        pixels = rgb[start+rows.start:start+length][labels[rows] == k]
        if len(pixels) < .017*w*h:
            return None
        shoes.append((x, x+w, w, last, np.median(pixels, axis=0)))
    (l, a, u, p, c), (b, r, v, q, d) = sorted(shoes, key=lambda s: s[0])
    if (a > center+.02*h or b < center-.02*h or b-a < .012*h or r-l > .54*h or
            abs((l+r)/2-center) > .07*h or min(u, v) < .62*max(u, v) or
            max(p, q) != end-1 or not .032*h < abs(p-q) <= .072*h or np.max(np.abs(c-d)) > 32):
        return None
    return dict(source='staggered', separation_y=start, paired_rows=min(p,q)-start+1,
                centers=[[(l+a-1)/2,p], [(b+r-1)/2,q]], widths=[u,v])
