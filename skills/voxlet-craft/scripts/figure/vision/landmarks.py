"""Inference on a whole view and a foreground crop. Always return canvas pixels."""
import cv2 as cv
import numpy as np
import onnxruntime as ort
import torch
from anime_face_detector._landmark import load_landmark_model
from contrast import dot_seed
from face_cues import cheek_arc
from features import eye_votes
from weights import verify


def boxes(net, image, roi):
    x, y, w, h = roi
    n = 640
    scale = n / max(w, h)
    sx, sy = round(w*scale), round(h*scale)
    if min(sx, sy) < 1:
        return []
    ix, iy = (n-sx)//2, (n-sy)//2
    batch = np.full((n, n, 3), 114, np.uint8)
    batch[iy:iy+sy, ix:ix+sx] = cv.resize(image[y:y+h, x:x+w], (sx, sy))
    rgb = np.ascontiguousarray(batch[None, :, :, ::-1].transpose(0, 3, 1, 2), np.float32) / 255
    data = net.run(None, {"images": rgb})[0][0].T
    if data.shape[1] != 5 or not np.isfinite(data).all():
        raise ValueError("Invalid detector result")
    # This pinned detector gives center, dimensions, score. Only retain
    # separate peaks, including strong faces beyond the leading subject.
    kept = []
    for i in np.argsort(-data[:, 4], kind="stable")[:80]:
        cx, cy, bw, bh, score = map(float, data[i])
        if score < 0.035:
            break
        cx, cy = x + (cx-ix) * w/sx, y + (cy-iy) * h/sy
        bw, bh = bw*w/sx, bh*h/sy
        if min(bw, bh) < 3 or not (x <= cx < x+w and y <= cy < y+h):
            continue
        if not any(abs(cx-a) < .45*u and abs(cy-b) < .45*v for a, b, u, v, _ in kept):
            kept.append([cx, cy, bw, bh, score])
    return kept


class Features:
    def __init__(self, directory):
        verify(directory)
        cv.setNumThreads(1)
        torch.set_num_threads(2)
        options = ort.SessionOptions()
        options.intra_op_num_threads = 2
        self.face = ort.InferenceSession(str(directory / "face.onnx"),
                                         sess_options=options, providers=["CPUExecutionProvider"])
        self.points = load_landmark_model(str(directory / "hrnet.safetensors"), device="cpu")

    def run(self, bgr, bounds):
        h, w = bgr.shape[:2]
        x, y, width, height = bounds
        views = [boxes(self.face, bgr, [0, 0, w, h])]
        if width*height < w*h*.85:
            views.append(boxes(self.face, bgr, bounds))
        if max((r[4] for view in views for r in view), default=0) < .3:
            # One extra close-up if the model has only a weak whole-body box.
            yy = min(h, y+round(height*.66))
            views.append(boxes(self.face, bgr, [x, y, width, yy-y]))
        detected = sorted([r for view in views for r in view], key=lambda v: -v[4])
        # A geometric seed is explicitly marked and never counted as a
        # detection by the neural model.
        seed = [x+width*.5, y+height*.265, min(width*.84, height*.38), height*.35, 0.]
        cx, cy, fw, fh, confidence = detected[0] if detected else seed
        multiple = any(score >= .38 and (abs(cx-a) > .55*fw or abs(cy-b) > .55*fh)
                       for a, b, _, _, score in detected[1:])
        probes = [[cx-fw*k/2, cy-fh*k/2, cx+fw*k/2, cy+fh*k/2] for k in (.88, 1.10, 1.27)]
        ax, ay, u, v, _ = seed
        if confidence < .45:
            probes.append([ax-.5*u, ay-.5*v, ax+.5*u, ay+.5*v])
        landmarks = self.points.detect(bgr, probes)
        if not np.isfinite(landmarks).all():
            raise ValueError("Non-finite facial landmark predictions")
        box = [cx, cy, fw, fh, confidence]
        if confidence < .28 and not multiple:
            pair = dot_seed(bgr, box)
            if pair is not None and cheek_arc(bgr, pair) is not None:
                box, landmarks = self._refine(bgr, box, landmarks, pair)
        return box, multiple, landmarks

    def _refine(self, bgr, box, points, pair):
        """Use a measured dot pair to place local probes, never to assign a score."""
        _, _, fw, fh, score = box
        x, y = pair.mean(0)
        gap = pair[1, 0]-pair[0, 0]
        local = self.points.detect(bgr, [[x-r, y-r, x+r, y+r] for r in (.9*gap, 1.1*gap)])
        if not np.isfinite(local).all():
            raise ValueError("Non-finite facial landmark predictions")
        centered = [float(x), float(y), fw, fh, 0.]

        def supports(p):
            found, _ = eye_votes([p], centered)
            return found is not None and np.max(np.linalg.norm(found-pair, axis=1)) < .15*gap

        # At least two probes must agree, including one close-up. Keep
        # every observation for the final spread and jaw checks.
        hits = sum(supports(p) for p in local)
        if not hits or hits + sum(supports(p) for p in points) < 2:
            return box, points
        r = round(1.5*gap)
        left, top = max(0, round(x)-r), max(0, round(y)-r)
        roi = [left, top, min(2*r, bgr.shape[1]-left), min(2*r, len(bgr)-top)]
        close = boxes(self.face, bgr, roi)
        if not close and not score:
            # Still an unverified geometric seed. It can report measurements
            # for review but cannot pass the new-source detector gate.
            return centered, np.concatenate((points, local))
        if len(close) == 1:
            a, b, w, h, confidence = close[0]
            if (confidence > score and abs(a-x) < .4*gap and abs(b-y) < .65*gap and
                    np.all(abs(pair-[a, b]) < [.5*w, .5*h])):
                return close[0], np.concatenate((points, local))
        return box, points

    def reflected_box(self, bgr, pair, marks):
        """Look for the same detected face from both directions on one local crop."""
        x, y = pair.mean(0)
        gap = pair[1, 0]-pair[0, 0]
        # Pixel-centered square. Keep the crop fixed through reflection and
        # padding changes, including a sliver outside the registered canvas.
        r = round(2.25*gap)
        l, t = round(x)-r, round(y+.4*gap)-r
        side = 2*r+1
        h, w = bgr.shape[:2]
        patch = bgr[max(0,t):t+side, max(0,l):l+side]
        gray = cv.cvtColor(patch, cv.COLOR_BGR2GRAY)
        gray = cv.copyMakeBorder(gray, max(0,-t), max(0,t+side-h),
                                 max(0,-l), max(0,l+side-w), cv.BORDER_CONSTANT, value=232)
        image = cv.cvtColor(cv.equalizeHist(gray), cv.COLOR_GRAY2BGR)
        marks["contrast_probes"] = 0
        votes = []
        for mirrored in (False, True):
            view = image[:, ::-1] if mirrored else image
            marks["contrast_probes"] += 1
            found = boxes(self.face, view, [0, 0, side, side])
            if len(found) != 1:
                return None
            a, b, width, height, score = found[0]
            cx, cy = l+(side-a if mirrored else a), t+b
            if (abs(cx-x) > .35*gap or abs(cy-y) > .55*gap or
                    not np.all(abs(pair-[cx, cy]) < [.5*width, .5*height])):
                return None
            votes.append([cx, cy, width, height, score])
        if np.max(abs(np.subtract(*votes)[:4])) < .3*gap:
            return votes
        return None
