"""Read original pixels into inference tensors. No image output or source edits."""
import base64
import io
import json
import numpy as np
from PIL import Image


def tensor(source):
    with Image.open(source, formats=("PNG",)) as im:
        if im.is_animated or im.width*im.height > Image.MAX_IMAGE_PIXELS:
            raise ValueError("Measure one registered static PNG")
        return np.asarray(im.convert("RGBA"))


def inactive_parts(doc):
    # Match Document::inactive_parts at default equipment. Every descendant
    # of a disabled socket option is off, irrespective of painter order.
    off = set()
    for slot in doc.get("sockets", {}).values():
        selected = slot.get("default")
        if selected is not None and selected not in slot["options"]:
            raise ValueError("Unknown default socket option")
        off.update(part for name, part in slot["options"].items() if name != selected)
    if off:
        children = {}
        for part, spec in doc["parts"].items():
            children.setdefault(spec.get("parent"), []).append(part)
        pending = list(off)
        while pending:
            for part in children.get(pending.pop(), ()):
                if part not in off:
                    off.add(part)
                    pending.append(part)
    return off


def read(path, rep):
    if rep is None:
        return tensor(path), []
    doc = json.loads(path.read_text(encoding="utf-8"))
    if "source_chunks" in doc:
        # The compiler only extracts surface point tables and imported
        # samples. Pixel tiles remain inline in its registered document.
        if doc["source_chunks"] != 1 or doc["revision"] != path.stem:
            raise ValueError("Unregistered source manifest")
        doc = doc["source"]
    if any(driver.get("rep") in (None, rep) for driver in doc.get("drivers", {}).values()):
        raise ValueError("A driven view requires evaluated transforms and visibility")
    art = doc["representations"][rep]
    live = art["live"]
    w, h = art["canvas"]
    # Work only in the unposed, unscaled source canvas. Avoid pretending to
    # reproduce camera, variant, tint or live pose effects.
    if not (0 < w <= 65535 and 0 < h <= 65535 and w * h <= Image.MAX_IMAGE_PIXELS):
        raise ValueError("Invalid or oversized measurement canvas")
    off = inactive_parts(doc)
    # The GPU skips consumers of absent masks. A mask-only layer remains
    # available to consumers but never contributes its own visible pixels.
    visible = [layer for layer in live["layers"]
               if layer["part"] not in off and layer.get("mask") not in off]
    sources = {layer["part"]: layer for layer in visible}
    inputs = {}
    for layer in visible:
        mask = layer.get("mask")
        if mask is not None and (mask not in sources or sources[mask].get("mask") is not None):
            raise ValueError("Unknown or nested mask")
        keys = layer.get("keys", {}).get("__rest", [{}])
        if len(keys) != 1 or keys[0].get("hidden") or set(keys[0]) - {"frame", "hidden"}:
            raise ValueError("Expected one visible rest drawing without a transform")
        key = keys[0]
        name = layer["frames"][key.get("frame", 0)]
        tile = live["tiles"][name]
        plane = tensor(io.BytesIO(base64.b64decode(tile["png"], validate=True)))
        x, y = tile["origin"]
        rows, cols = plane.shape[:2]
        if x < 0 or y < 0 or x + cols > w or y + rows > h:
            raise ValueError("Tile outside its canvas")
        inputs[layer["part"]] = (name, x, y, plane)

    # Store coverage and premultiplied color for the detector only. The
    # authoritative layers and their masks stay in the Voxlet source.
    rgba = np.zeros((h, w, 4), dtype=np.uint8)
    layers = []
    for layer in visible:
        part = layer["part"]
        name, x, y, plane = inputs[part]
        rows, cols = plane.shape[:2]
        a = plane[:, :, 3]
        # Project before collecting indices. A dense 8K layer should not
        # allocate two int64 arrays the size of its entire visible area.
        ys = np.flatnonzero(a.any(axis=1))
        xs = np.flatnonzero(a.any(axis=0))
        bounds = None if not len(xs) else [int(xs.min()) + x, int(ys.min()) + y,
                                          int(xs.max()) + x + 1, int(ys.max()) + y + 1]
        mask = layer.get("mask")
        layers.append(dict(part=part, tile=name, bounds=bounds, mask=mask,
                           mask_only=layer.get("mask_only", False)))
        if layer.get("mask_only") or bounds is None:
            continue
        if len(visible) == 1 and mask is None:
            rgba[y:y+rows, x:x+cols] = plane
            continue
        gain = a.astype(np.float32) / 255
        if mask:
            _, mx, my, stencil = inputs[mask]
            cover = np.zeros_like(gain)
            u = max(x, mx)
            v = max(y, my)
            right = min(x + cols, mx + stencil.shape[1])
            bottom = min(y + rows, my + stencil.shape[0])
            if u < right and v < bottom:
                cover[v-y:bottom-y, u-x:right-x] = stencil[v-my:bottom-my, u-mx:right-mx, 3]
            gain *= cover / 255
        target = rgba[y:y+rows, x:x+cols]
        opacity = gain + (1 - gain) * target[:, :, 3] / 255
        mix = (gain / np.maximum(opacity, 1e-9))[:, :, None]
        target[:, :, :3] = np.rint(target[:, :, :3] * (1 - mix) + plane[:, :, :3] * mix)
        target[:, :, 3] = np.rint(opacity * 255)
    return rgba, layers
