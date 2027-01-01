"""Local image evidence for a possible pair of pupils and a lower face."""
import cv2 as cv
import numpy as np


def enclosing_eyes(bgr, alpha, net, spots, pair):
    """Two distinct light eye interiors must each contain one darker pupil."""
    if net is None or spots is None:
        return False
    gap = net[1, 0] - net[0, 0]
    if (np.max(np.linalg.norm(net-spots[1], axis=1)) > .20*gap or
            np.max(np.linalg.norm(net-pair, axis=1)) > .45*gap):
        return False
    left, top = np.maximum(0, np.floor(np.min(net, axis=0)-gap).astype(int))
    right, base = np.ceil(np.max(net, axis=0)+gap).astype(int)
    if not (0 <= left < bgr.shape[1] and 0 <= top < len(bgr) and right > left and base > top):
        return False
    region = np.s_[top:base, left:right]
    gray = cv.cvtColor(bgr[region], cv.COLOR_BGR2GRAY)
    _, components, stats, _ = cv.connectedComponentsWithStats(
        np.uint8((gray > 217) & (alpha[region] >= 96)))
    seen = set()
    for eye, pupil in zip(net, pair):
        x, y = np.rint(eye-[left, top]).astype(int)
        if not (0 <= x < gray.shape[1] and 0 <= y < gray.shape[0]):
            return False
        label = components[y, x]
        if not label or label in seen:
            return False
        seen.add(label)
        a, b, w, h, area = stats[label]
        u, v = pupil-[left, top]
        if max(w, h) >= gap or area <= .40*w*h:
            return False
        # A cheek dot near an eye can lie in its bounding rectangle.
        shell = cv.findNonZero(np.uint8(components[b:b+h, a:a+w] == label))
        if cv.pointPolygonTest(cv.convexHull(shell), (float(u-a), float(v-b)), False) <= 0:
            return False
    return True


def cheek_arc(bgr, pair):
    """Follow the connected paint around the mouth, excluding the central neck."""
    ex, ey = pair.mean(0)
    gap = pair[1, 0]-pair[0, 0]
    x, y = round(ex), round(ey)
    radius = round(.10*gap)
    top, left = round(ey-.35*gap), round(ex-gap)
    bottom, right = round(ey+1.8*gap), round(ex+gap)
    if (radius < 1 or abs(pair[1, 1]-pair[0, 1]) > .5*gap or min(left, top) < 0 or
            bottom > len(bgr) or right > bgr.shape[1]):
        return None
    # Estimate the enclosing material from the bridge. No skin palette.
    bridge = np.median(bgr[y-radius:y+radius+1, x-radius:x+radius+1], axis=(0, 1))
    patch = bgr[top:bottom, left:right].astype(np.float32)
    similar = np.max(abs(patch-bridge.astype(np.float32)), axis=2) < 32
    _, labels = cv.connectedComponents(np.uint8(similar))
    origin = labels[y-top, x-left]
    if not origin:
        return None
    face = labels == origin
    _, cavities, stats, centers = cv.connectedComponentsWithStats(np.uint8(~face))
    eyes = {cavities[round(v)-top, round(u)-left] for u, v in pair}
    if 0 in eyes or len(eyes) != 2:
        return None
    mouths = []
    for i, ((a, b, w, h, n), (cx, cy)) in enumerate(zip(stats[1:], centers[1:]), 1):
        if i in eyes:
            if a == 0 or b == 0 or a+w == face.shape[1] or b+h == face.shape[0]:
                return None
            continue
        if (abs(left+cx-ex) < .18*gap and .24*gap < top+cy-ey < 1.1*gap and
                .20*gap < w < 1.6*gap and w > 1.2*h and n > .45*w*h and
                a > 0 and b > 0 and a+w < face.shape[1] and b+h < face.shape[0]):
            mouths.append(top+b+h)
    if len(mouths) != 1:
        return None
    # The neck can share the face paint. Fit the two visible flanks,
    # requiring a downward bulge and low residual on both sides.
    u = (np.arange(left, right)-ex)/gap
    sides = (.22 < abs(u)) & (abs(u) < .65)
    contour = bottom-1-np.argmax(face[::-1], axis=0)
    if (not np.all(face[:, sides].any(axis=0)) or contour[sides].max() >= bottom-1 or
            contour[x-left] >= bottom-1):
        return None
    coef = np.polyfit(u[sides], contour[sides], 2)
    error = np.mean(abs(np.polyval(coef, u[sides])-contour[sides]))
    if (-2*gap < coef[0] < -.08*gap and abs(coef[1]) < .45*gap and error < .04*gap and
            mouths[0]+.035*gap < coef[2] < ey+1.7*gap):
        return float(coef[2]+.5)
    return None


def _cavity_center(label, holes, stats, img, visible, bridge, gap):
    """Peel away thin ink attached to an otherwise solid eye."""
    l, t, w, h, area = stats[label]
    if (min(l, t) <= 0 or l+w >= holes.shape[1] or t+h >= holes.shape[0] or
            not (.07*gap < w < 1.25*gap and .08*gap < h < 2.10*gap and
                 .30 < w/h < 1.60 and area > .50*w*h)):
        return None
    mask = holes[t:t+h, l:l+w] == label
    pixels = img[t:t+h, l:l+w][mask]
    if not visible[t:t+h, l:l+w][mask].all() or np.median(np.linalg.norm(pixels-bridge, axis=1)) < 130:
        return None
    distance = cv.distanceTransform(np.pad(np.uint8(mask), 1), cv.DIST_L2, 5)[1:-1, 1:-1]
    y, x = np.where(distance > .35*distance.max())
    return l+x.mean(), t+y.mean(), area, w/h


def closed_face(bgr, alpha, marks):
    """Recover missing jaws from closed paint surrounding two neural votes."""
    if marks.get("spread") is None or marks["spread"] >= .05:
        return None
    net = np.array(marks["heatmap_pair"])
    ex, ey = net.mean(0)
    gap = net[1, 0]-net[0, 0]
    if gap < 16 or abs(net[1, 1]-net[0, 1]) > .2*gap:
        return None
    r = round(.09*gap)
    top, left = max(0, round(ey-1.5*gap)), max(0, round(ex-2*gap))
    right, bottom = min(bgr.shape[1], round(ex+2*gap)), min(len(bgr), round(ey+2.9*gap))
    x, y = round(ex)-left, round(ey)-top
    if not (r <= x < right-left-r and r <= y < bottom-top-r):
        return None
    img = bgr[top:bottom, left:right]
    visible = alpha[top:bottom, left:right] >= 96
    bridge = np.median(img[y-r:y+r+1, x-r:x+r+1], axis=(0, 1)).astype(np.float32)
    colored = np.max(abs(img-bridge), axis=2) < 32
    _, paint = cv.connectedComponents(np.uint8(colored & visible))
    local = paint[y-r:y+r+1, x-r:x+r+1]
    origin = int(np.bincount(local.ravel()).argmax())
    if not origin or np.mean(local == origin) < .55:
        return None
    face = paint == origin
    _, holes, stats, _ = cv.connectedComponentsWithStats(np.uint8(~face))
    eyes = []
    for a, b in net:
        u, v = round(a)-left, round(b)-top
        if not (0 <= u < right-left and 0 <= v < bottom-top) or not holes[v, u]:
            return None
        center = _cavity_center(holes[v, u], holes, stats, img, visible, bridge, gap)
        if center is None:
            return None
        eyes.append(center)
    (a, b, s, f), (u, v, z, q) = eyes
    d = u-a
    pair = np.array([[a, b], [u, v]]) + [left, top]
    if (abs(v-b) > .18*d or abs(np.log(f/q)) > .45 or min(s, z) < .32*max(s, z) or
            abs(gap-d) > .18*d or abs(pair[:, 0].mean()-ex) > .15*gap or
            np.max(abs(pair[:, 1]-net[:, 1])) > .42*d):
        return None
    # Require the curve inferred from the cheeks to explain the center too.
    # A same-colored neck usually breaks the extrapolation at the midline.
    cx, cy = pair.mean(0)
    axis = (np.arange(left, right)-cx)/d
    band = abs(axis) < .68
    sides = band & (abs(axis) > .22)
    contour = bottom-1-np.argmax(face[::-1], axis=0)
    if (sides.sum() < 6 or not face[:, band].any(axis=0).all() or
            contour[band].max() >= bottom-1):
        return None
    curve = np.polyfit(axis[sides], contour[sides], 2)
    error = abs(np.polyval(curve, axis[band])-contour[band])
    curvature, slope, jaw = curve
    if not (-1.5*d < curvature < -.10*d and abs(slope) < .35*d and
            .42*d < jaw-cy < 2.15*d and error.mean() < .025*d and error.max() < .085*d):
        return None
    step = max(1, round(.04*d))
    strip = img[:, abs(axis) < .20].astype(np.float32)
    seq = np.arange(max(top+step, round(jaw)-step), min(bottom-step, round(jaw)+3*step))
    if not len(seq) or not strip.size:
        return None
    edge = np.linalg.norm(strip[seq-top+step]-strip[seq-top-step], axis=2) / 380
    strength = np.median(edge, axis=1)
    peak = int(strength.argmax())
    if strength[peak] <= .2:
        return None
    evidence = dict(arc_y=float(jaw), arc_error=float(error.mean()/d),
                    edge_y=int(seq[peak]), edge_strength=float(strength[peak]))
    return pair, [float(cx), float(jaw)], evidence


def tall_pupils(bgr, alpha, net):
    """Check for two dark, elongated irises with highlights near the neural votes."""
    gap = net[1, 0]-net[0, 0]
    if gap < 24 or abs(net[1, 1]-net[0, 1]) > .2*gap:
        return None
    cx, cy = net.mean(0)
    left, top = round(cx-.9*gap), round(cy-.35*gap)
    right, bottom = round(cx+.9*gap), round(cy+.65*gap)
    if min(left, top) < 0 or right > bgr.shape[1] or bottom > len(bgr):
        return None
    img = bgr[top:bottom, left:right]
    visible = alpha[top:bottom, left:right] >= 96
    if not visible.any():
        return None
    # Fringe and lashes can join the pupil at every luminance threshold.
    # Isolate locally low chroma, then check both interiors against their flanks.
    chroma = img.max(axis=2)-img.min(axis=2)
    ink = visible & (chroma <= np.percentile(chroma[visible], 10))
    _, labels, stats, centers = cv.connectedComponentsWithStats(np.uint8(ink))
    gray = cv.cvtColor(img, cv.COLOR_BGR2GRAY)
    pair = []
    for a, b in net:
        hits = []
        for i, (x, y, w, h, area) in enumerate(stats[1:], 1):
            if (min(x, y) <= 0 or x+w >= right-left or y+h >= bottom-top or
                    not (.08*gap < w < .32*gap and .24*gap < h < .64*gap and
                         .2 < w/h < .65 and area > .55*w*h)):
                continue
            u, v = centers[i]+[left, top]
            if abs(a-u) > .6*w or not .10*gap < v-b < .30*gap:
                continue
            pad = round(.5*w)
            roi = np.s_[y:y+h, max(0, x-pad):x+w+pad]
            mask = labels[roi] == i
            outer = gray[roi][visible[roi] & ~mask]
            if outer.size < .5*w*h:
                continue
            flank = np.median(outer)
            glints = np.nonzero(mask & (gray[roi] >= flank))[0]
            if (np.median(gray[roi][mask]) < .7*flank and
                    glints.size > .03*area and glints.mean() < .4*h):
                hits.append((u, v, w, h))
        if len(hits) != 1:
            return None
        pair.append(hits[0])
    a, b = np.array(pair)
    if abs(a[1]-b[1]) > .08*gap or np.max(abs(np.log(a[2:]/b[2:]))) > .25:
        return None
    return np.array(pair)[:, :2]


def lower_face_break(bgr, pair, jaw):
    """Check whether material between the eyes still supports the proposed jaw."""
    cx, cy = pair.mean(0)
    gap = pair[1, 0]-pair[0, 0]
    start, end = round((cy+jaw[1])/2), round(jaw[1]-.08*gap)
    if end <= start or end > len(bgr):
        return False
    r = round(.04*gap)

    def sample(x, y):
        u, v = round(x), round(y)
        return np.median(bgr[v-r:v+r+1, u-r:u+r+1], axis=(0, 1))

    bridge = sample(cx, cy)
    scale = np.linalg.norm(bridge-np.mean([sample(*p) for p in pair], axis=0))
    strip = bgr[start:end, round(cx-.2*gap):round(cx+.2*gap)]
    # A small mouth or a narrow outline cannot account for the whole band.
    return bool(scale > 0 and np.percentile(np.linalg.norm(strip-bridge, axis=2), 25) > .5*scale)
