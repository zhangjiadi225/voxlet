"""Extract redundant measurements in the unscaled source coordinate system."""
from hashlib import sha256

import cv2 as cv
import numpy as np

from features import eyes, chin
from face_cues import closed_face, lower_face_break, tall_pupils
from detail import detail
from footprint import closed_pair, staggered_pair, stance_axis
from planes import read
from support import platform, runs, touching_toes


def component(alpha):
    # A transparent margin is optional. Don't mistake a full, opaque background
    # for a silhouette even if a surrounding blank canvas was added on import.
    _, labels, stats, _ = cv.connectedComponentsWithStats((alpha >= 128).astype(np.uint8))
    if len(stats) < 2:
        raise ValueError("No visible foreground")
    index = int(1 + np.argmax(stats[1:, 4]))
    x, y, w, h, area = map(int, stats[index])
    mask = labels == index
    opaque = area / (w*h) > .96
    return [x, y, w, h], mask, opaque


def crown_support(alpha, bounds, mask):
    """Follow faint antialiasing back to strong ink on a connected hair tip."""
    x, y, w, h = bounds
    margin = min(y, round(.025*h))
    if not margin or h < 42:
        return y
    # Keep the original alpha >= 128 support rule. A lower threshold can
    # connect consecutive stroke fragments, but cannot create a new tip.
    roi = np.s_[y-margin:y+margin+1, x:x+w]
    ink = alpha[roi]
    if not np.any(ink[:margin] >= 128):
        return y
    _, labels = cv.connectedComponents((ink >= 96).astype(np.uint8))
    linked = np.isin(labels[:margin], np.unique(labels[mask[roi]]))
    rows = np.nonzero(linked & (ink[:margin] >= 128))[0]
    return y-margin+int(rows.min()) if rows.size else y


def foreground(rgba):
    bounds, mask, opaque = component(rgba[:, :, 3])
    if not opaque:
        return bounds, mask, "alpha"
    # Uniform rectangular backdrops supply measurement evidence only. Keep
    # the actual artwork intact and never warp or discard its background.
    x, y, w, h = bounds
    patch = rgba[y:y+h, x:x+w, :3]
    border = np.concatenate((patch[0], patch[-1], patch[:, 0], patch[:, -1]))
    color = np.median(border, axis=0)
    if np.mean(np.max(np.abs(border-color), axis=1) < 8) > .92:
        contrast = np.max(np.abs(patch.astype(np.float32)-color.astype(np.float32)), axis=2)
        region = np.zeros(mask.shape, dtype=np.uint8)
        region[y:y+h, x:x+w] = np.uint8(contrast > 22)*255
        if np.any(region):
            box, support, full = component(region)
            if not full:
                return box, support, "flat_border"
    return bounds, mask, None


def feet(mask, bounds, center, inner=False):
    """Trace two separated supports near the base, excluding thin props."""
    x, y, w, h = bounds
    rows = []
    start = y + round(h*.73)
    for line in range(start, y+h):
        spans = [(a, b) for a, b in runs(mask[line]) if b-a >= max(1, (.009 if inner else .018)*h)]
        left = [r for r in spans if r[1] <= center+max(1, .01*h)]
        right = [r for r in spans if r[0] > center-max(1, .01*h)]
        if not (left and right):
            continue
        (a, b), (c, d) = left[-1], right[0]
        if (c-b < 1 or c-b > .39*h or abs((a+b+c+d)/4-center) > .12*h or
                min(b-a, d-c)/max(b-a, d-c) < .34):
            continue
        rows.append([int(line), int(a), int(b), int(c), int(d)])
    last = y+h-1
    tail = [row for row in rows if row[0] > last-h*.14]
    valid = (len(tail) >= max(3, h*.055) and tail[-1][0] >= last-.045*h)
    # Joined ankles may yield a gap only at the tips. Count this shorter
    # span only when both tips reach the actual lower silhouette.
    if not valid and len(tail) >= max(4, h*.025) and tail[-1][0] >= last-.006*h:
        valid = tail[-1][4]-tail[-1][1] < .44*h
    if not valid:
        return None, dict(paired_rows=len(tail))
    band = np.array(tail)
    centers = np.median((band[:, [1, 3]]+band[:, [2, 4]]-1)/2, axis=0)
    spans = np.percentile(band[:, [2, 4]]-band[:, [1, 3]], 75, axis=0)
    pad = max(1, round(.012*h))
    tips = []
    for u, s in zip(centers, spans):
        cover = mask[tail[0][0]:last+1, max(0, int(u-s/2)-pad):int(u+s/2)+pad+1]
        lines = np.where(cover.any(axis=1))[0]
        if not lines.size:
            return None, dict(paired_rows=len(tail))
        tips.append([float(u), int(lines[-1]+tail[0][0])])
    return max(t[1] for t in tips), dict(paired_rows=len(tail), centers=tips,
                                          separation_y=rows[0][0], widths=spans.tolist())


def joined_base(mask, rgb, bounds, center):
    """Trace a compact sole back to two expanding, evenly spaced lobes."""
    x, y, w, h = bounds
    if h < 42:
        return None
    start, end = y+h-round(.14*h), y+h
    crop = np.s_[start:end, x:x+w]
    ink = mask[crop]
    # Only masked source colors count. Compositing over a light backdrop
    # changes the apparent color of a partially transparent bottom row.
    color = np.median(rgb[crop][-1, ink[-1]], axis=0)
    match = ink & np.all(np.abs(rgb[crop].astype(np.float32)-color.astype(np.float32)) < 32, axis=2)
    base = []
    pairs = []
    for i in reversed(range(len(match))):
        spans = [(int(l+x), int(r+x)) for l, r in runs(match[i]) if r-l > .055*h]
        if not pairs and len(spans) == 1:
            a, b = spans[0]
            if not (.20*h < b-a < .58*h and abs((a+b)/2-center) < .05*h and
                    b-a >= .85*ink[i].sum()):
                return None
            base.append((a+b-1)/2)
            continue
        if len(spans) != 2 or not .02*h <= len(base) <= .09*h:
            break
        (a, b), (c, d) = spans
        if abs((a+b+c+d)/4-base[0]) > .05*h or min(b-a, d-c) <= .6*max(b-a, d-c):
            break
        pairs.append([i+start, a, b, c, d])
    if len(pairs) < max(4, h*.025):
        return None
    # A flat hem or two parallel stripes above a border do not converge.
    _, l, r, u, v = pairs[0]
    _, a, b, c, d = pairs[-1]
    if u-r > .035*h or min((r-l)-(b-a), (v-u)-(d-c), (c-b)-(u-r)) < .02*h:
        return None
    _, a, b, c, d = pairs[len(pairs)//2]
    last = end-1
    return dict(paired_rows=len(pairs), source="joined_sole", separation_y=pairs[-1][0],
                widths=[b-a, d-c], centers=[[(a+b-1)/2,last],[(c+d-1)/2,last]])


def chin_stroke(bgr, pair, jaw, evidence):
    """Remove the offset of a wide edge filter when neural support is sparse."""
    if jaw is None or evidence["heatmap_count"] >= 2 or "cheek_arc_y" in evidence:
        return jaw
    step = round(.05*(pair[1, 0]-pair[0, 0]))
    x, edge = round(jaw[0]), evidence["edge_y"]
    start, stop = edge-2*step, edge+3*step+1
    radius = 3*step
    if step < 2 or start < 0 or stop > len(bgr) or x-radius < 0 or x+radius >= bgr.shape[1]:
        return jaw
    strip = cv.cvtColor(bgr[start:stop, x-radius:x+radius+1], cv.COLOR_BGR2GRAY)
    profile = np.median(strip, axis=1)
    bright, dark = np.median(profile[:step]), np.min(profile)
    if bright-dark < 64:
        return jaw
    for a, b in runs(profile < .5*(bright+dark)):
        if abs(a-2*step) > step+1:
            continue
        # Center a thin ink line, or use the interface to a dark garment.
        y = float(start + ((a+b-1)/2 if b < len(strip) and b-a <= 3*step else a-.5))
        if 1 < abs(y-jaw[1]) <= 3*step:
            evidence["stroke_y"] = y
            return [jaw[0], y]
        break
    return jaw


def profile(mask, top, jaw, base, center):
    """Observed widths and heights, without assigning invisible joints."""
    height = base-top
    # A central run or symmetric runs. Background between two boots should
    # never be counted as solid matter.
    result = []
    for f in (.08, .28, .45, .60, .79, .91):
        y = round(jaw + (base-jaw)*f)
        spans = runs(mask[y])
        if not len(spans):
            continue
        l = spans[:, 0]
        r = spans[:, 1]
        inside = (l < center+height*.22) & (r > center-height*.22)
        if inside.any():
            result.append(dict(y=y, coverage=int(np.sum((r-l)[inside])),
                               span=[int(l[inside][0]), int(r[inside][-1])]))
    return result


def measure(features, path, rep=None):
    rgba, layers = read(path, rep)
    h, w = rgba.shape[:2]
    alpha = rgba[:, :, 3]
    bounds, mask, foreground_kind = foreground(rgba)
    x, y, width, height = bounds
    # Only the detector composite needs float intermediates. Bound those
    # by row count while retaining the native source coordinate system.
    bgr = np.empty((h, w, 3), dtype=np.uint8)
    for start in range(0, h, 256):
        rows = slice(start, start+256)
        gain = alpha[rows, :, None].astype(np.float32) / 255
        bgr[rows] = np.rint(rgba[rows, :, 2::-1]*gain + 232*(1-gain))
    box, multiple, points = features.run(bgr, bounds)
    pair, method, marks = eyes(points, box, bgr, alpha, layers)
    jaw, boundary = (chin(points, box, pair, bgr, alpha) if pair is not None else (None, {}))
    if (len(layers) == 1 and foreground_kind == "alpha" and not multiple and
            (jaw is None or not box[4] or (method == "heatmaps" and marks.get("spots") is None)) and
            not boundary.get("heatmap_count")):
        closed = closed_face(bgr, alpha, marks)
        if closed is not None and (not box[4] or
                np.all(abs(closed[0]-box[:2]) < .5*np.array(box[2:4]))):
            pair, jaw, arc = closed
            method = "closed_ink"
            boundary.update(heatmap_count=0, **arc)
            if not box[4]:
                votes = features.reflected_box(bgr, pair, marks)
                if votes:
                    marks["source_box"] = box
                    marks["reflected_boxes"] = votes
                    box = min(votes, key=lambda b: b[4])
    jaw = chin_stroke(bgr, pair, jaw, boundary)
    # Retain the original jaw candidate. A corrected iris pair cannot prove
    # that the edge below belongs to the face, especially through a covering.
    if (method == "heatmaps" and not multiple and len(layers) == 1 and
            foreground_kind == "alpha" and box[4] >= .28 and marks["spread"] is not None and
            marks["spread"] < .05 and not boundary.get("heatmap_count")):
        pupils = tall_pupils(bgr, alpha, pair)
        if pupils is not None:
            pair, method = pupils, "tall_pupils"
            if jaw is not None and lower_face_break(bgr, pair, jaw):
                boundary["bridge_break"] = True
    center = float(pair[:, 0].mean()) if pair is not None else box[0]
    reasons = []
    if foreground_kind != "alpha":
        reasons.append("opaque_background")
    if multiple:
        reasons.append("multiple_faces")
    if height < 42:
        reasons.append("low_resolution")
    if pair is None:
        reasons.append("missing_eyes")
    if jaw is None:
        reasons.append("missing_chin")
    elif boundary.get("bridge_break"):
        reasons.append("unverified_face_boundary")
    support, boots = (None, {}) if not foreground_kind else feet(mask, bounds, center)
    if support is not None:
        boots["source"] = "outer"
    if foreground_kind == 'alpha' and support is None and pair is not None:
        # A black contour can join shoes that are divided in the painted
        # interior. Require two terminal color runs plus a compact footprint.
        value = cv.cvtColor(bgr, cv.COLOR_BGR2GRAY)
        bottom = y+height-1
        for shade in (28, 64, 100):
            sole, evidence = feet(mask & (value > shade), bounds, center, True)
            if sole is None or sole < bottom-.022*height:
                continue
            (a,_), (b,_) = evidence["centers"]
            row = np.flatnonzero(mask[bottom-round(.055*height)])
            if (abs((a+b)/2-center) > .085*height or b-a > .38*height or
                    b-a < .45*sum(evidence["widths"]) or not len(row) or
                    row[-1]-row[0] > .53*height):
                continue
            row = np.flatnonzero(mask[bottom])
            radius = max(evidence["widths"])
            if not len(row) or not np.any((row >= a-radius) & (row <= b+radius)):
                continue
            support, boots = bottom, {**evidence, "source": "painted_split", "level": shade}
            break
        if support is None:
            joined = joined_base(mask, rgba[:, :, :3], bounds, center)
            if joined:
                support, boots = bottom, joined
        if support is None and jaw is not None and .27*height < jaw[1]-y < .72*height:
            # A side glance is a poor estimate of the load-bearing axis.
            # Only use terminal support from the original alpha component.
            axis = stance_axis(mask, bounds, center)
            if axis is not None:
                tip, pair_at_base = feet(mask, bounds, axis)
                if tip is not None and bottom-tip <= .015*height:
                    support, boots = tip, {**pair_at_base, "source": "lower_axis"}
                else:
                    joined = closed_pair(mask, rgba[:, :, :3], bounds, axis)
                    if joined:
                        support, boots = bottom, joined
            if support is None:
                staggered = staggered_pair(mask, rgba[:, :, :3], bounds, center)
                if staggered:
                    support, boots = bottom, staggered
    if (foreground_kind == "alpha" and len(layers) == 1 and pair is not None
            and jaw is not None and .27*height < jaw[1]-y < .72*height):
        if support is None:
            toes = touching_toes(mask, rgba[:, :, :3], bounds, center)
            if toes:
                support, boots = y+height-1, toes
        else:
            raised = platform(mask, rgba[:, :, :3], bounds, center, boots)
            if raised is not None:
                support, boots = raised
                if support is not None:
                    # Hash the complete registered strip, not just occupied
                    # pixels. The layer reader owns a contiguous RGBA buffer.
                    boots["platform"]["digest"] = sha256(rgba[support+1:]).hexdigest()
    crown = y if foreground_kind else None
    if foreground_kind == "alpha":
        crown = crown_support(alpha, bounds, mask)
    if support is None:
        reasons.append("unverified_feet")
    fraction = None
    sections = []
    if support is not None and jaw is not None:
        fraction = (jaw[1]-crown)/(support-crown)
        if not .278 <= fraction <= .71:
            reasons.append("outside_chibi_range")
        if 0 < fraction < 1:
            sections = profile(mask, crown, jaw[1], support, center)
    gap = None
    if pair is not None:
        dx, dy = pair[1]-pair[0]
        gap = float(np.hypot(dx, dy))
        if (abs(dy) > .29*dx or abs(center-(x+width/2)) > .22*height or
                not .064 <= gap/height <= .40):
            reasons.append("unverified_frontal_pose")
    # Confidence is a consistency index. It is not a calibrated probability.
    agreement = (min(1, box[4]/.66)*.30 + .20*(pair is not None) +
                 .20*(jaw is not None and not boundary.get("bridge_break")) + .10*(support is not None) +
                 .10*(boundary.get('heatmap_count', 0) >= 2) +
                 .10*(method in ('ink_and_heatmaps', 'paired_ink', 'pupils', 'masked_ink')))
    supported = (method == "ink_and_heatmaps" and marks["spread"] is not None and
                 marks["spread"] < .05 and boundary.get('edge_strength', 0) > .30)
    if method in ('glints', 'pupils') and (boundary.get('heatmap_count', 0) >= 2 or
            (box[4] >= .20 and boundary.get('edge_strength', 0) > .27)):
        supported = True
    # Small resampling changes can weaken the detection box. A dark pair
    # alone may be cheek paint. Require both a landmark vote and independent
    # spot extraction to corroborate each pupil, plus a strong lower edge.
    if method == "pupils" and boundary.get("edge_strength", 0) > .60 and all(
            vote is not None and np.max(np.linalg.norm(pair-vote, axis=1)) < .1*gap
            for vote in (marks["heatmap_pair"], marks["spots"])):
        supported = True
    # A geometric seed never authorizes a new source. A draft may still
    # be tracked against its verified original under the stricter drift test.
    if method == 'closed_ink':
        supported = True
    if not box[4] or (box[4] < .28 and not supported):
        reasons.append("weak_face_evidence")
    if (boundary.get('spread') or 0) > .24:
        reasons.append("unstable_chin")
    texture = detail(rgba, jaw[1], support, center, support-crown) if not reasons else None
    return dict(canvas=[w, h], bounds=bounds, layers=layers, crown=crown, detail=texture,
                eyes=None if pair is None else pair.tolist(), eye_gap=gap, chin=jaw,
                sole=support, head_end=fraction, heads=1/fraction if fraction and fraction>0 else None,
                confidence=round(agreement, 5), reasons=reasons, sections=sections,
                evidence=dict(detector=box, multiple=multiple, eye_source=method, eyes=marks,
                              chin=boundary, feet=boots, foreground=foreground_kind))
