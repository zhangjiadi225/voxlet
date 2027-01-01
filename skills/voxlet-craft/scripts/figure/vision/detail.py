"""Read-only stroke and silhouette observations for a continuous body warp."""
import cv2 as cv
import numpy as np
from ornaments import ornaments


def lines(data, w, h, y0, height):
    """Long non-horizontal strokes in registered canvas units."""
    hh, ww = data.shape[:2]
    if min(hh, ww) < 18:
        return []
    # A neutral backing exposes both interior strokes and silhouette edges.
    gray = cv.cvtColor(data[:, :, :3], cv.COLOR_RGB2GRAY) + (1-data[:, :, 3])*.65
    segments = cv.createLineSegmentDetector().detect(np.uint8(np.rint(255*gray)))[0]
    if segments is None:
        return []
    spans = []
    for x1, y1, x2, y2 in segments.reshape(-1, 4).tolist():
        p = [(x1+.5)*w/ww, y0+(y1+.5)*h/hh]
        q = [(x2+.5)*w/ww, y0+(y2+.5)*h/hh]
        length = np.hypot(p[0]-q[0], p[1]-q[1])
        if (abs(p[1]-q[1]) < .07*height or length < .095*height or
                any(not (0 <= x <= w and y0 <= y <= y0+h) for x, y in (p,q))):
            continue
        spans.append((length, [p,q]))
    return [pair for _, pair in sorted(spans, reverse=True)[:24]]


def carried_lines(rgba, jaw, sole, height, lower):
    """Follow straight contours through an otherwise artificial jaw cut.

    Require two long nearby traces on both sides of the cut. If present,
    also bridge short interruptions in collinear lower strokes, e.g. an
    emblem covering a straight seam. Avoid linking separate silhouettes.
    """
    start = max(0, round(jaw - .44*height))
    stop = min(len(rgba), int(sole)+1)
    h, w = stop-start, rgba.shape[1]
    if height < 96 or min(h,w) < 18:
        return []
    scale = min(1, 768/max(w,h))
    size = (round(w*scale), round(h*scale))
    if min(size) < 18:
        return []
    data = cv.resize(rgba[start:stop], size, interpolation=cv.INTER_AREA).astype(np.float32)/255
    data[:, :, :3] *= data[:, :, 3:]
    def ordered(pair):
        return sorted(pair, key=lambda p:p[1])
    traces = []
    for pair in lines(data,w,h,start,height):
        (a,b),(u,v) = ordered(pair)
        if b < jaw-.045*height and v > jaw+.045*height and v-b > .18*height:
            slope = (u-a)/(v-b)
            traces.append((slope, a+(jaw-b)*slope, ordered(pair)))
    through = [edge for slope,x,edge in traces if any(
        abs(theta-slope)<.08 and max(1,.003*height)<abs(y-x)<.08*height for theta,y,_ in traces)]
    if not through:
        return []
    body = [ordered(pair) for pair in lower]
    for p,q in body:
        for a,b in body:
            gap = a[1]-q[1]
            if not 0 <= gap < .09*height or b[1]-p[1] < .25*height:
                continue
            slope = (b[0]-p[0])/(b[1]-p[1])
            if max(abs(x-p[0]-(y-p[1])*slope) for x,y in (q,a)) > max(.8,.002*height):
                continue
            xs,ys = np.linspace(q,a,13).astype(int).T
            if np.any(rgba[ys.clip(0,len(rgba)-1),xs.clip(0,w-1),3] < 128):
                continue
            through.append([p,b])
    return through[:12]


def detail(rgba, jaw, sole, center, height):
    y0, y1 = max(0, round(jaw)), min(len(rgba), int(sole)+1)
    h, w = y1-y0, rgba.shape[1]
    # Bound the inference tensor even for large source canvases. Keep its
    # coordinate conversion explicit, including surrounding transparent ink.
    if min(h, w) < 4 or height <= 0:
        return None
    ratio = min(1, 512/max(h, w))
    ww, hh = max(4, round(w*ratio)), max(4, round(h*ratio))
    data = cv.resize(rgba[y0:y1], (ww, hh), interpolation=cv.INTER_AREA).astype(np.float32)/255
    data[:, :, :3] *= data[:, :, 3:]
    ink = data[:, :, 3] >= .5
    x = ((np.arange(ww)+.5)*w/ww - (center+.5))/height
    # A straight stroke has only one large structure-tensor eigenvalue.
    # The smaller one emphasizes corners and round details such as fasteners.
    gy, gx = np.gradient(data, axis=(0, 1))
    def product(a, b):
        return cv.blur(np.sum(a*b, axis=2), (5, 5))
    xx, yy, xy = product(gx, gx), product(gy, gy), product(gx, gy)
    corners = np.maximum(0, (xx+yy - np.hypot(xx-yy, 2*xy))*.5)
    rows = []
    for ids in np.array_split(np.arange(hh), min(hh, 24)):
        radius = np.abs(x[np.nonzero(ink[ids])[1]])
        rows.append(dict(y=y0 + (.5+float(ids.mean()))*h/hh,
                         radius=float(np.quantile(radius, .97)) if radius.size else 0.,
                         corners=float(corners[ids].sum()/ids.size)))
    sides = [float(np.sum(ink[:, select])*w*h/(ww*hh*height**2))
             for select in (x < -.23, x > .23)]
    # Preserve the lateral position of dense motifs. A single pressure
    # per scan line cannot distinguish an outstretched hand from plain cloth.
    grid = dict(bounds=[0, y0, w, h], cells=[])
    if h >= 40:
        cols = min(96, max(8, round(20*w/h)))
        for field in (ink, corners):
            cell = cv.resize(field.astype(np.float32), (cols, 20), interpolation=cv.INTER_AREA)
            grid["cells"].append(np.round(cell.astype(np.float64), 5).tolist())
    relations = []
    body = lines(data, w, h, y0, height)
    return dict(rows=rows, outer_area=sides, grid=grid, lines=body,
                carried=carried_lines(rgba, jaw, sole, height, body),
                ornaments=ornaments(rgba, jaw, sole, height, relations), ties=relations)
