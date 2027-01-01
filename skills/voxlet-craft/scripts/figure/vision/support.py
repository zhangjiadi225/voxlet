"""Additional single-drawing support cues, in source pixel coordinates."""
import numpy as np


def runs(row):
    return np.where(np.diff(np.pad(row, (1, 1))))[0].reshape(-1, 2)


def touching_toes(mask, rgb, bounds, center):
    """Match a short two-tip silhouette to a separate pair of painted uppers."""
    x, y, w, h = bounds
    if h < 100:
        return None
    end = y+h
    tips = []
    for j in range(end-1, end-round(.035*h)-1, -1):
        spans = [(int(a), int(b)) for a, b in runs(mask[j]) if b-a >= .015*h]
        if len(spans) != 2:
            if tips or j < end-1:
                break
            continue
        (a, b), (c, d) = spans
        if not (.06*h <= d-a <= .20*h and c-b <= .03*h and
                min(b-a, d-c) >= .60*max(b-a, d-c) and abs((a+d)/2-center) <= .09*h):
            break
        tips.append((j, a, b, c, d))
    if len(tips) < max(3, .008*h):
        return None
    first, a, b, c, d = tips[-1]
    if tips[0][3]-tips[0][2] < c-b+.005*h:
        return None
    # A split hem can look like two toes. Require the two tips to join,
    # then separate again in paint inside a continuous ankle silhouette.
    if not mask[first-1, b-1:c+1].all():
        return None
    colors = []
    centers = []
    for l, r in ((a, b), (c, d)):
        ink = mask[first:end, l:r]
        colors.append(np.median(rgb[first:end, l:r][ink], axis=0))
        last = int(np.flatnonzero(ink.any(axis=1))[-1])+first
        centers.append([(l+r-1)/2, last])
    left, right = colors
    if np.max(np.abs(left-right)) > 32 or max(y for _, y in centers) != end-1:
        return None
    joined = 0
    uppers = []
    lo, hi = max(x, a-round(.04*h)), min(x+w, d+round(.04*h))
    for j in range(first-1, end-round(.085*h)-1, -1):
        ink = mask[j, lo:hi]
        span = np.flatnonzero(ink)
        if not span.size or span[-1]-span[0]+1 != span.size or span.size > 1.5*(d-a):
            break
        same = ink & np.all(np.abs(rgb[j, lo:hi]-(left+right)/2) < 32, axis=1)
        spans = [(int(l)+lo, int(r)+lo) for l, r in runs(same) if r-l > .012*h]
        if len(spans) == 1 and spans[0][1]-spans[0][0] >= .70*(d-a):
            joined += 1
        if joined < max(2, .005*h) or len(spans) != 2:
            continue
        (l, r), (u, v) = spans
        if (u-r >= .01*h and abs((l+r-1)/2-centers[0][0]) < .025*h and
                abs((u+v-1)/2-centers[1][0]) < .025*h):
            uppers.append(j)
    if len(uppers) < max(2, .005*h) or first-uppers[-1] < .025*h:
        return None
    return dict(source="touching_toes", paired_rows=len(tips), upper_rows=len(uppers),
                separation_y=uppers[-1], widths=[b-a, d-c], centers=centers)


def _wheels(mask, boots, h):
    """Both lower supports must agree with a round terminal disc."""
    (a, y), (b, z) = boots["centers"]
    left, right = boots["widths"]
    if not (.14*h < b-a < .42*h and abs(y-z) < .02*h and
            .035*h <= min(left, right) and max(left, right) < .15*h and
            min(left, right) > .8*max(left, right)):
        return False
    for (u, v), width in zip(boots["centers"], boots["widths"]):
        # Leave out the top where a narrow support can touch the wheel.
        t, l, r = int(v-.86*width), max(0, int(u-.77*width)), min(mask.shape[1], int(u+.77*width)+1)
        yy, xx = np.ogrid[t:v+1, l:r]
        disc = (xx-u)**2+(yy-(v-.5*(width-1)))**2 <= (.52*width)**2
        base = mask[t:v+1, l:r]
        if np.sum(base[-1]) > .70*width or np.sum(disc & base) < .82*np.sum(disc | base):
            return False
    return True


def platform(mask, rgb, bounds, center, boots):
    """Detect a broad deck above two round supports. Never use wheel bottoms
    as feet. With ambiguous upper shoes return a refusal with the evidence."""
    x, y, w, h = bounds
    if h < 120 or not _wheels(mask, boots, h):
        return None
    end = y+h
    (a, _), (b, _) = boots["centers"]
    radius = .5*min(boots["widths"])
    rows = []
    left, right = x, x+w
    for j in range(end-round(.23*h), end-round(.04*h)):
        span = np.flatnonzero(mask[j, x:x+w])
        if (len(span) > max(.28*h, b-a+2*radius) and span[-1]-span[0]+1 == len(span)
                and x+span[0] <= a-radius and x+span[-1] >= b+radius):
            rows.append(j)
            left = max(left, int(x+span[0]))
            right = min(right, int(x+span[-1]+1))
    if (not rows or rows[-1]-rows[0]+1 != len(rows) or not .01*h <= len(rows) <= .065*h
            or not 1.6*radius <= end-rows[-1] <= 3.5*radius):
        return None
    top, bottom = rows[0], rows[-1]
    deck = dict(top=top, bottom=bottom, lower_supports=boots["centers"])
    upper = []
    for j in range(top-round(.015*h), top-round(.12*h)-1, -1):
        spans = [(int(l), int(r)) for l, r in runs(mask[j]) if r-l >= .04*h]
        if len(spans) != 2:
            if upper or top-j > .02*h:
                break
            continue
        (l, r), (u, v) = spans
        axis = (l+r+u+v)/4
        if (max(r-l, v-u) > .23*h or min(r-l, v-u) < .5*max(r-l, v-u) or u-r > .18*h or
                abs(axis-center) > .16*h or abs(axis-(a+b)/2) > .10*h):
            break
        upper.append((j, l, r, u, v))
    unknown = (None, dict(source="ambiguous_platform", paired_rows=len(upper), platform=deck))
    if len(upper) < max(3, .032*h):
        return unknown
    _, l, r, u, v = upper[len(upper)//2]
    # Locate the first uniform row under both shoes. The deck itself can
    # have an outline, so require a paint change followed by a solid band.
    if l < left or v > right:
        return unknown
    # Include a little exposed deck to distinguish two adjacent, identical
    # shoe materials from the material underneath.
    side = (v-l)//4
    strip = rgb[top:bottom+1, max(left, l-side):min(right, v+side)].astype(np.float32)
    median = np.median(strip, axis=1, keepdims=True)
    coverage = np.mean(np.max(np.abs(strip-median), axis=2) < 24, axis=1)
    clear = np.flatnonzero((coverage[:-1] > .94) & (coverage[1:] > .94))
    if not clear.size or clear[0] < 1 or np.min(coverage[:clear[0]]) > .70:
        return unknown
    sole = top+int(clear[0])-1
    return sole, dict(source="raised_platform", platform=deck, paired_rows=len(upper),
                      centers=[[(l+r-1)/2, sole], [(u+v-1)/2, sole]],
                      separation_y=upper[-1][0], widths=[r-l, v-u])
