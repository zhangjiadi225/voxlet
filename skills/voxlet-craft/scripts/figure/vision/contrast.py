"""Symmetric local contrast peaks for dot eyes and catchlights."""
import cv2 as cv
import numpy as np


def contrast_pair(bgr, alpha, box):
    return _pair(bgr, alpha, box, False)


def dot_seed(bgr, box):
    """One off-center, high-contrast pair may suggest where to probe next."""
    found = _pair(bgr, None, box, True)
    if found is None:
        return None
    cx, cy, w, h, _ = box
    pair = found[1]
    if all(_in_window((x-cx)/w, (y-cy)/h) for x, y in pair):
        return None
    return pair


def _in_window(dx, dy):
    return .06 <= abs(dx) <= .425 and -.40 < dy < .13


def _pair(bgr, alpha, box, probe):
    cx, cy, w, h, _ = box
    left, top = max(0, int(cx-.68*w)), max(0, int(cy-.56*h))
    patch = bgr[top:round(cy+(.8 if probe else .32)*h), left:round(cx+.68*w)]
    if not patch.size:
        return None
    value = cv.cvtColor(patch, cv.COLOR_BGR2GRAY)
    hh, ww = value.shape
    valid = np.ones(value.shape, bool) if probe else alpha[top:top+hh, left:left+ww] >= 96
    best = None
    # On flat art there may be no eyelid ring. A dark ellipse or a pair of
    # small highlights surrounded by a darker field still supplies evidence.
    levels = [(94, False)] if probe else [(48, False), (94, False), (130, False), (217, True)]
    for level, bright in levels:
        plane = (value > level if bright else value < level) & valid
        _, _, stats, centers = cv.connectedComponentsWithStats(plane.astype(np.uint8))
        # Tiny highlights occupy whole pixels even when the box varies
        # by a fraction of a pixel between two observations.
        min_width = round(.014*w) if bright else .014*w
        min_height = round(.019*w) if bright else .019*w
        sides = [[], []]
        for (x, y, width, height, area), (u, v) in zip(stats[1:], centers[1:]):
            fill = area/(width*height)
            if not (min_width <= width <= .27*w and min_height <= height <= .34*w and
                    .24 < width/height < 3.2 and area >= 3 and fill > .46):
                continue
            if x <= 0 or y <= 0 or x+width >= ww or y+height >= hh:
                continue
            if bright and max(width,height) > .115*w:
                continue
            dx, dy = (left+u-cx)/w, (top+v-cy)/h
            if probe:
                if not (abs(dx) < .52 and abs(dy) < .60 and .38 < width/height < 1.8 and
                        .51 < fill < .93 and area >= 5):
                    continue
            elif not _in_window(dx, dy):
                continue
            # Require a real intensity change, including outside the same
            # shape. This disambiguates weak blush from high-contrast pupils.
            pad = max(1, round(.22*max(width,height)))
            rows = slice(max(0,y-pad),y+height+pad)
            cols = slice(max(0,x-pad),x+width+pad)
            inner = value[rows, cols][plane[rows, cols]]
            outer = value[rows, cols][~plane[rows, cols] & valid[rows, cols]]
            if not inner.size or not outer.size:
                continue
            contrast = (np.mean(inner)-np.mean(outer)) * (1 if bright else -1) / 255
            if contrast < (.4 if probe else .29):
                continue
            sides[int(dx > 0)].append((left+u, top+v, float(area), float(width/height), contrast))
        low, high = [sorted(side, key=lambda p:-p[4])[:16] for side in sides]
        for x, y, a, aspect, strength in low:
            for u, v, b, ratio, gain in high:
                separation = (u-x)/w
                if not .20 < separation < .76 or abs(v-y) > .22*(u-x):
                    continue
                diff = abs(np.log(a/b))
                shape = abs(np.log(aspect/ratio))
                if diff > .87 or shape > .68:
                    continue
                if probe:
                    if (abs(x+u-2*cx) > .4*w or abs(v-y) > .15*(u-x) or diff > .43 or
                            shape > .4 or max(a, b) > .25*(u-x)**2):
                        continue
                    # Multiple plausible pairs cannot corroborate a new box.
                    if best is not None:
                        return None
                energy = (abs(x+u-2*cx)/w*1.45 + abs(v-y)/h*1.65 +
                          abs((y+v)/2-cy+.12*h)/h*.72 + abs(separation-.43)*.62 +
                          diff*.18 + shape*.12 + .18*(1-min(strength,gain)) + .05*bright)
                if best is None or energy < best[0]:
                    best = (float(energy), np.array([[x,y],[u,v]]), 'glints' if bright else 'pupils')
    return best
