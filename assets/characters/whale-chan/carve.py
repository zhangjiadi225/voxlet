#!/usr/bin/env python3
"""
High-resolution (48x38x64) true-color 3-view voxel carver for DeepSeek Whale-chan.
Carves directly from reference-turnaround.jpg into multi-part rgba-slices VoxletBundle.
"""
import base64
import json
import math
from collections import deque
from pathlib import Path
from PIL import Image

ASSET_DIR = Path(__file__).resolve().parent
REPO_ROOT = ASSET_DIR.parent.parent.parent
REF_IMAGE_PATH = ASSET_DIR / "reference-turnaround.jpg"

# Unified character voxel grid dimensions
W = 48
D = 38
H = 64

# Measured bounding boxes & core symmetry axes from reference-turnaround.jpg (1376x768)
TOP_Y = 41
FEET_Y = 710
IMG_H = FEET_Y - TOP_Y + 1  # 670 px

FRONT_BOUNDS = (52, 512)
FRONT_CX = 260.6

SIDE_BOUNDS = (542, 902)
SIDE_HEAD_CY_PX = 685.5  # maps to voxel Y_CORE

BACK_BOUNDS = (916, 1350)
BACK_CX = 1126.4

# Voxel anchor coordinates
X_CORE = 23.5
Y_CORE = 22.5
SCALE_PX_TO_VOX = H / IMG_H  # 64 / 670


def load_reference():
    im = Image.open(REF_IMAGE_PATH).convert("RGB")
    iw, ih = im.size
    px = im.load()

    # Estimate studio background RGB per row from border strips
    row_bg = []
    for y in range(ih):
        rs = gs = bs = n = 0
        for x in list(range(0, 26)) + list(range(iw - 26, iw)):
            r, g, b = px[x, y]
            rs += r
            gs += g
            bs += b
            n += 1
        row_bg.append((rs / n, gs / n, bs / n))

    fg = [[False] * iw for _ in range(ih)]
    for y in range(TOP_Y, FEET_Y + 1):
        br, bg, bb = row_bg[y]
        for x in range(iw):
            r, g, b = px[x, y]
            # Slightly stricter threshold near feet so floor shadow isn't captured
            thresh = 48 if y > 690 else 34
            if abs(r - br) + abs(g - bg) + abs(b - bb) > thresh:
                fg[y][x] = True

    # 1-pass despeckle (remove isolated 1px speckles)
    clean_fg = [[False] * iw for _ in range(ih)]
    for y in range(TOP_Y, FEET_Y + 1):
        for x in range(1, iw - 1):
            if not fg[y][x]:
                continue
            nbrs = (
                fg[y - 1][x]
                + fg[y + 1][x]
                + fg[y][x - 1]
                + fg[y][x + 1]
            )
            if nbrs >= 2:
                clean_fg[y][x] = True

    # Eroded interior mask (1px away from background) to avoid JPEG edge color bleeding
    inner_fg = [[False] * iw for _ in range(ih)]
    for y in range(TOP_Y + 1, FEET_Y):
        for x in range(1, iw - 1):
            if (
                clean_fg[y][x]
                and clean_fg[y - 1][x]
                and clean_fg[y + 1][x]
                and clean_fg[y][x - 1]
                and clean_fg[y][x + 1]
            ):
                inner_fg[y][x] = True

    return im, px, iw, ih, clean_fg, inner_fg


def vx_to_front_px(vx):
    return FRONT_CX + (vx - X_CORE) / SCALE_PX_TO_VOX


def vx_to_back_px(vx):
    # Back view is rotated 180 deg around Z: left-to-right in back view is -X in front view
    return BACK_CX - (vx - X_CORE) / SCALE_PX_TO_VOX


def vy_to_side_px(vy):
    # In side view (facing left): smaller x is FRONT (+Y), larger x is BACK (-Y)
    return SIDE_HEAD_CY_PX - (vy - Y_CORE) / SCALE_PX_TO_VOX


def vz_to_img_y(vz):
    return FEET_Y - (vz + 0.5) / SCALE_PX_TO_VOX


def sample_mask(fg, cx_px, cy_px, x_min, x_max):
    ix = int(round(cx_px))
    iy = int(round(cy_px))
    if iy < TOP_Y or iy > FEET_Y or ix < x_min or ix > x_max:
        return False
    hits = 0
    total = 0
    for dy in (-2, 0, 2):
        for dx in (-2, 0, 2):
            yy = iy + dy
            xx = ix + dx
            if TOP_Y <= yy <= FEET_Y and x_min <= xx <= x_max:
                total += 1
                if fg[yy][xx]:
                    hits += 1
    return total > 0 and hits * 2 >= total


def sample_clean_rgb(px, fg, inner_fg, cx_px, cy_px, x_min, x_max):
    ix = max(x_min, min(x_max, int(round(cx_px))))
    iy = max(TOP_Y, min(FEET_Y, int(round(cy_px))))

    if inner_fg[iy][ix]:
        return px[ix, iy]

    # Step radially to find closest clean interior pixel (avoids dark JPEG edge fringe)
    best_dist = 999999
    best_rgb = None
    for r in range(1, 8):
        for dy in range(-r, r + 1):
            for dx in range(-r, r + 1):
                yy = iy + dy
                xx = ix + dx
                if TOP_Y <= yy <= FEET_Y and x_min <= xx <= x_max and inner_fg[yy][xx]:
                    d2 = dx * dx + dy * dy
                    if d2 < best_dist:
                        best_dist = d2
                        best_rgb = px[xx, yy]
        if best_rgb is not None:
            return best_rgb

    # Fallback to any foreground pixel nearby
    for r in range(0, 8):
        for dy in range(-r, r + 1):
            for dx in range(-r, r + 1):
                yy = iy + dy
                xx = ix + dx
                if TOP_Y <= yy <= FEET_Y and x_min <= xx <= x_max and fg[yy][xx]:
                    return px[xx, yy]
    return px[ix, iy]


def bezier2(p0, p1, p2, t):
    u = 1.0 - t
    return (
        u * u * p0[0] + 2 * u * t * p1[0] + t * t * p2[0],
        u * u * p0[1] + 2 * u * t * p1[1] + t * t * p2[1],
        u * u * p0[2] + 2 * u * t * p1[2] + t * t * p2[2],
    )


def build_carved_volume():
    im, px, iw, ih, fg, inner_fg = load_reference()

    front_mask = [[False] * W for _ in range(H)]
    back_mask = [[False] * W for _ in range(H)]
    side_mask = [[False] * D for _ in range(H)]

    for z in range(H):
        iy = vz_to_img_y(z)
        for x in range(W):
            front_mask[z][x] = sample_mask(fg, vx_to_front_px(x), iy, *FRONT_BOUNDS)
            back_mask[z][x] = sample_mask(fg, vx_to_back_px(x), iy, *BACK_BOUNDS)
        for y in range(D):
            side_mask[z][y] = sample_mask(fg, vy_to_side_px(y), iy, *SIDE_BOUNDS)

    occ = [[[False] * W for _ in range(D)] for _ in range(H)]

    # Carve main humanoid silhouette (head, hair, maid outfit, arms, legs)
    # Exclude the tail fluke region on Front right side (z=8..24, x>=39) from body carving;
    # the 3D curved whale tail will be carved cleanly below.
    for z in range(H):
        # Measure core half-width rx(z) around X_CORE and core depth [y_back, y_front] around Y_CORE
        f_xs = [x for x in range(W) if front_mask[z][x] and not (8 <= z <= 24 and x >= 39)]
        b_xs = [x for x in range(W) if back_mask[z][x] and not (8 <= z <= 24 and x <= 8)]
        s_ys = [y for y in range(D) if side_mask[z][y]]
        if not s_ys or (not f_xs and not b_xs):
            continue

        # In side view, separate main body/hair from separated tail tip (look for gap or y < 12 when z < 26)
        core_ys = [y for y in s_ys if not (z <= 25 and y <= 11)]
        if not core_ys:
            continue
        y_min_c, y_max_c = min(core_ys), max(core_ys)
        cy_z = 0.5 * (y_min_c + y_max_c)
        ry_z = max(2.0, 0.5 * (y_max_c - y_min_c) + 0.6)

        all_xs = f_xs if f_xs else b_xs
        x_min_c, x_max_c = min(all_xs), max(all_xs)
        rx_z = max(2.0, 0.5 * (x_max_c - x_min_c) + 0.6)

        for y in range(D):
            if not side_mask[z][y]:
                continue
            if z <= 25 and y <= 11:
                continue  # tail zone handled separately
            for x in range(W):
                if 8 <= z <= 24 and x >= 39:
                    continue  # don't let front tail fluke extrude into arm/skirt
                in_fb = front_mask[z][x] or back_mask[z][x]
                if not in_fb:
                    continue

                # Gentle elliptical corner chamfer on head/skirt/torso so 360° stays round,
                # while keeping side whale-fin ears & headband realistically thin front-to-back!
                is_ear_fin = 41 <= z <= 51 and abs(x - X_CORE) >= 11.2
                is_ahoge = z >= 57
                is_legs = z <= 7

                if is_ear_fin:
                    # Whale-fin ears sit in the mid-coronal plane (y=19..24) and taper toward tips
                    ear_t = min(1.0, (abs(x - X_CORE) - 11.2) / 10.5)
                    ear_half_d = 3.2 - ear_t * 1.6
                    if abs(y - 21.5) > ear_half_d:
                        continue
                elif 51 <= z <= 56 and abs(x - X_CORE) >= 6.5:
                    # White maid headband rim stays sleek front-to-back (y=19..25)
                    if abs(y - 22.0) > 3.2:
                        continue
                elif not is_ahoge and not is_legs:
                    dx = (x - X_CORE) / rx_z
                    dy = (y - cy_z) / ry_z
                    if dx * dx + dy * dy > 1.10:
                        continue

                # Keep legs separated (gap between left and right shoes/socks)
                if z <= 10 and not front_mask[z][x]:
                    continue
                # Front bangs/face side accuracy
                if z >= 31 and y >= 24 and not front_mask[z][x]:
                    continue
                # Back hair accuracy
                if z >= 12 and y <= 18 and not back_mask[z][x]:
                    continue

                occ[z][y][x] = True

    # Carve plump, 3D-coherent curved whale tail connecting lower back bow (X_CORE, 16, 17)
    # dipping down to (28, 7, 7) and sweeping out to the fluke on viewer's right (39, 5, 19)
    tail_occ = [[[False] * W for _ in range(D)] for _ in range(H)]
    p0 = (X_CORE, 16.5, 16.5)
    p1 = (31.0, 4.5, 4.5)
    p2 = (39.5, 6.5, 17.5)
    steps = 120
    for i in range(steps + 1):
        t = i / steps
        tx, ty, tz = bezier2(p0, p1, p2, t)
        rad = 4.0 - t * 2.15
        for z in range(max(0, int(tz - rad - 1)), min(H, int(tz + rad + 2))):
            for y in range(max(0, int(ty - rad - 1)), min(D, int(ty + rad + 2))):
                for x in range(max(0, int(tx - rad - 1)), min(W, int(tx + rad + 2))):
                    if ((x - tx) ** 2 + (y - ty) ** 2 + (z - tz) ** 2) <= rad * rad:
                        tail_occ[z][y][x] = True

    # Symmetrical curved dual-lobed tail fluke at tip (around x=39.5, y=6.5, z=17.5)
    for lobe in (-1, 1):
        for s in range(21):
            f = s / 20.0
            fx = 39.5 + lobe * (1.2 + f * 5.2)
            fy = 6.5 - f * 1.4
            fz = 17.5 + f * 4.5
            r = 2.0 - f * 0.85
            for z in range(max(0, int(fz - r - 1)), min(H, int(fz + r + 2))):
                for y in range(max(0, int(fy - r - 1)), min(D, int(fy + r + 2))):
                    for x in range(max(0, int(fx - r - 1)), min(W, int(fx + r + 2))):
                        dx = (x - fx) / (r * 1.25)
                        dy = (y - fy) / (r * 1.0)
                        dz = (z - fz) / (r * 0.75)
                        if dx * dx + dy * dy + dz * dz <= 1.0:
                            tail_occ[z][y][x] = True

    # Prune tiny disconnected noise components from main body (keep component >= 20 voxels)
    visited = [[[False] * W for _ in range(D)] for _ in range(H)]
    for z in range(H):
        for y in range(D):
            for x in range(W):
                if not occ[z][y][x] or visited[z][y][x]:
                    continue
                comp = []
                q = deque([(z, y, x)])
                visited[z][y][x] = True
                while q:
                    cz, cy, cx_ = q.popleft()
                    comp.append((cz, cy, cx_))
                    for dz, dy, dx in ((1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)):
                        nz, ny, nx = cz + dz, cy + dy, cx_ + dx
                        if 0 <= nz < H and 0 <= ny < D and 0 <= nx < W and occ[nz][ny][nx] and not visited[nz][ny][nx]:
                            visited[nz][ny][nx] = True
                            q.append((nz, ny, nx))
                if len(comp) < 25:
                    for cz, cy, cx_ in comp:
                        occ[cz][cy][cx_] = False

    # Color projection (1:1 true-color from 3 views + subtle contact AO)
    rgba_vol = [[[(0, 0, 0, 0)] * W for _ in range(D)] for _ in range(H)]

    # Tail palette sampled directly from canonical whale-tail colors
    TAIL_DARK = (21, 32, 66)
    TAIL_MID = (32, 48, 96)
    TAIL_LIGHT = (182, 200, 224)

    for z in range(H):
        iy = vz_to_img_y(z)
        for y in range(D):
            for x in range(W):
                is_tail = tail_occ[z][y][x] and not occ[z][y][x]
                if not occ[z][y][x] and not is_tail:
                    continue

                if is_tail:
                    # Underside pale blue-gray vs midnight-navy top/fluke
                    under = (z <= 12 and y < 14) and (
                        not tail_occ[max(0, z - 1)][y][x]
                        or not tail_occ[max(0, z - 2)][y][x]
                    )
                    r, g, b = TAIL_LIGHT if under else (TAIL_MID if z >= 15 else TAIL_DARK)
                    rgba_vol[z][y][x] = (r, g, b, 255)
                    continue

                # Determine surface exposure normal for crisp view projection
                exp_front = y == D - 1 or not occ[z][y + 1][x]
                exp_back = y == 0 or not occ[z][y - 1][x]
                exp_left = x == 0 or not occ[z][y][x - 1]
                exp_right = x == W - 1 or not occ[z][y][x + 1]

                if y >= Y_CORE - 2 or exp_front and y >= Y_CORE - 5:
                    rgb = sample_clean_rgb(px, fg, inner_fg, vx_to_front_px(x), iy, *FRONT_BOUNDS)
                elif y <= Y_CORE - 4 or exp_back:
                    rgb = sample_clean_rgb(px, fg, inner_fg, vx_to_back_px(x), iy, *BACK_BOUNDS)
                elif exp_left or exp_right:
                    rgb = sample_clean_rgb(px, fg, inner_fg, vy_to_side_px(y), iy, *SIDE_BOUNDS)
                else:
                    rgb = sample_clean_rgb(px, fg, inner_fg, vx_to_front_px(x), iy, *FRONT_BOUNDS)

                # Subtle 3D contact AO (keeps bright whites & eyes vibrant)
                occ_above = sum(
                    1
                    for dx in (-1, 0, 1)
                    for dy in (-1, 0, 1)
                    if 0 <= z + 1 < H and 0 <= y + dy < D and 0 <= x + dx < W and occ[z + 1][y + dy][x + dx]
                )
                ao = 1.0 - max(0, occ_above - 4) * 0.015
                r = min(255, max(0, int(round(rgb[0] * ao))))
                g = min(255, max(0, int(round(rgb[1] * ao))))
                b = min(255, max(0, int(round(rgb[2] * ao))))
                rgba_vol[z][y][x] = (r, g, b, 255)

    return occ, tail_occ, rgba_vol


def synthesize_head_expression_frames(buf: bytearray, pw: int, pd: int, ph: int) -> dict[str, dict]:
    """Synthesize blink (f1_blink) and happy-smile (f2_happy) face frames from carved head f0."""
    skin = (221, 203, 194, 255)
    lash = (38, 22, 26, 255)
    blush = (228, 166, 174, 255)

    def make_variant(happy: bool) -> dict:
        v = bytearray(buf)
        eye_xs = set(range(12, 18)) | set(range(22, 28))
        # Find frontmost solid voxel per (lx, lz) in eye sockets and clear non-bangs to skin
        front_y: dict[tuple[int, int], int] = {}
        for lz in range(7, 13):
            for lx in range(12, 28):
                for ly in range(pd - 1, -1, -1):
                    idx = ((lz * pd + ly) * pw + lx) * 4
                    if v[idx + 3] > 0:
                        front_y[(lx, lz)] = ly
                        if lz >= 8 and lx in eye_xs:
                            r, g, b = v[idx], v[idx + 1], v[idx + 2]
                            is_blue_bangs = (lz >= 11) and (b > r + 40) and (b > 105)
                            if not is_blue_bangs:
                                for dy in (0, -1):
                                    y2 = ly + dy
                                    if y2 >= 0:
                                        i2 = ((lz * pd + y2) * pw + lx) * 4
                                        if v[i2 + 3] > 0:
                                            v[i2 : i2 + 4] = bytes(skin)
                        break

        def paint(pts: list[tuple[int, int]], rgba: tuple[int, int, int, int]) -> None:
            for lx, lz in pts:
                ly = front_y.get((lx, lz))
                if ly is None:
                    continue
                for dy in (0, -1):
                    y2 = ly + dy
                    if y2 >= 0:
                        i2 = ((lz * pd + y2) * pw + lx) * 4
                        if v[i2 + 3] > 0:
                            v[i2 : i2 + 4] = bytes(rgba)

        if happy:
            paint(
                [
                    (13, 9), (14, 10), (15, 10), (16, 9),
                    (23, 9), (24, 10), (25, 10), (26, 9),
                ],
                lash,
            )
            paint([(13, 7), (14, 7), (15, 7), (24, 7), (25, 7), (26, 7)], blush)
        else:
            paint(
                [
                    (12, 10), (13, 9), (14, 9), (15, 9), (16, 9),
                    (23, 9), (24, 9), (25, 9), (26, 9), (27, 10),
                ],
                lash,
            )

        return {
            "kind": "rgba-slices",
            "dimensions": {"width": pw, "depth": pd, "height": ph},
            "rgbaBase64": base64.b64encode(bytes(v)).decode("ascii"),
        }

    return {
        "f1_blink": make_variant(happy=False),
        "f2_happy": make_variant(happy=True),
    }


def partition_into_parts(occ, tail_occ, rgba_vol):
    """
    Partition every occupied voxel into one disjoint articulated part:
    - leg_l, leg_r (z = 0..8)
    - head (z >= 32, y >= 15 — face, eyes, headband, whale-fin ears, bangs, ahoge)
    - hair_back (z = 11..56, y <= 14 behind head/neck/shoulders)
    - arm_l, arm_r (z = 14..30, |x - X_CORE| >= 11.5)
    - tail (tail_occ voxels)
    - body (everything else: dress, apron, whale emblem, back bow, bodice, neck)
    """
    part_voxels = {
        "body": [],
        "leg_l": [],
        "leg_r": [],
        "arm_l": [],
        "arm_r": [],
        "tail": [],
        "head": [],
        "hair_back": [],
    }

    for z in range(H):
        for y in range(D):
            for x in range(W):
                rgba = rgba_vol[z][y][x]
                if rgba[3] == 0:
                    continue

                if tail_occ[z][y][x] and not occ[z][y][x]:
                    part_voxels["tail"].append((x, y, z, rgba))
                elif z <= 7 and abs(x - X_CORE) <= 9.5:
                    pid = "leg_l" if x < X_CORE else "leg_r"
                    part_voxels[pid].append((x, y, z, rgba))
                elif z >= 32:
                    if y <= 15 and z <= 51:
                        part_voxels["hair_back"].append((x, y, z, rgba))
                    else:
                        part_voxels["head"].append((x, y, z, rgba))
                elif 12 <= z <= 31 and y <= 15 and abs(x - X_CORE) <= 18:
                    # Separate white back bow (z=16..24, |x-X_CORE|<=6, y>=13) onto body
                    is_white = rgba[0] > 200 and rgba[1] > 205 and rgba[2] > 215
                    if 15 <= z <= 25 and abs(x - X_CORE) <= 6.5 and y >= 12 and is_white:
                        part_voxels["body"].append((x, y, z, rgba))
                    else:
                        part_voxels["hair_back"].append((x, y, z, rgba))
                elif 14 <= z <= 31 and abs(x - X_CORE) >= 11.2 and y >= 15:
                    pid = "arm_l" if x < X_CORE else "arm_r"
                    part_voxels[pid].append((x, y, z, rgba))
                else:
                    part_voxels["body"].append((x, y, z, rgba))

    # Tight-crop each part and compute exact anatomical joint pivots + zero-error world offsets
    world_pivots = {}
    part_models = {}

    for pid, vlist in part_voxels.items():
        if not vlist:
            continue
        xs = [v[0] for v in vlist]
        ys = [v[1] for v in vlist]
        zs = [v[2] for v in vlist]
        min_x, max_x = min(xs), max(xs)
        min_y, max_y = min(ys), max(ys)
        min_z, max_z = min(zs), max(zs)

        pw = max_x - min_x + 1
        pd = max_y - min_y + 1
        ph = max_z - min_z + 1

        buf = bytearray(pw * pd * ph * 4)
        for x, y, z, rgba in vlist:
            lx = x - min_x
            ly = y - min_y
            lz = z - min_z
            idx = ((lz * pd + ly) * pw + lx) * 4
            buf[idx] = rgba[0]
            buf[idx + 1] = rgba[1]
            buf[idx + 2] = rgba[2]
            buf[idx + 3] = rgba[3]

        if pid in ("body", "head"):
            px, py, pz = 0.5, 0.5, 0.0
        elif pid == "hair_back":
            px = 0.5
            py = round(min(1.0, (pd - 1.0) / pd), 4)
            pz = round(max(0.0, (ph - 4.0) / ph), 4)
        elif pid == "tail":
            front = [(x - min_x, y - min_y, z - min_z) for x, y, z, _ in vlist if (y - min_y) >= pd - 2]
            if not front:
                max_ly = max(y - min_y for _, y, _, _ in vlist)
                front = [(x - min_x, y - min_y, z - min_z) for x, y, z, _ in vlist if (y - min_y) == max_ly]
            ax = sum(v[0] for v in front) / len(front)
            ay = sum(v[1] for v in front) / len(front)
            az = sum(v[2] for v in front) / len(front)
            px = round((ax + 0.5) / pw, 4)
            py = round((ay + 0.5) / pd, 4)
            pz = round((az + 0.5) / ph, 4)
        elif pid == "arm_l":
            top_ys = [y - min_y for _, y, z, _ in vlist if (z - min_z) >= ph - 3]
            top_y_avg = sum(top_ys) / len(top_ys) if top_ys else pd * 0.5
            px = round(min(1.0, (pw - 1.5) / pw), 4)
            py = round((top_y_avg + 0.5) / pd, 4)
            pz = round(max(0.0, (ph - 2.0) / ph), 4)
        elif pid == "arm_r":
            top_ys = [y - min_y for _, y, z, _ in vlist if (z - min_z) >= ph - 3]
            top_y_avg = sum(top_ys) / len(top_ys) if top_ys else pd * 0.5
            px = round(max(0.0, 1.5 / pw), 4)
            py = round((top_y_avg + 0.5) / pd, 4)
            pz = round(max(0.0, (ph - 2.0) / ph), 4)
        elif pid in ("leg_l", "leg_r"):
            top_pts = [(x - min_x, y - min_y) for x, y, z, _ in vlist if (z - min_z) >= ph - 2]
            top_x_avg = sum(p[0] for p in top_pts) / len(top_pts) if top_pts else pw * 0.5
            top_y_avg = sum(p[1] for p in top_pts) / len(top_pts) if top_pts else pd * 0.5
            px = round((top_x_avg + 0.5) / pw, 4)
            py = round((top_y_avg + 0.5) / pd, 4)
            pz = 1.0
        else:
            px, py, pz = 0.5, 0.5, 0.0

        pivot = {"x": px, "y": py, "z": pz}

        # World pivot in unified grid coordinates relative to (X_CORE, Y_CORE, 0)
        wx = (min_x - 0.5) + pw * px - X_CORE
        wy = (min_y - 0.5) + pd * py - Y_CORE
        wz = float(min_z) + ph * pz

        frames_map = {
            "f0": {
                "kind": "rgba-slices",
                "dimensions": {"width": pw, "depth": pd, "height": ph},
                "rgbaBase64": base64.b64encode(bytes(buf)).decode("ascii"),
            }
        }
        if pid == "head":
            frames_map.update(synthesize_head_expression_frames(buf, pw, pd, ph))

        world_pivots[pid] = (wx, wy, wz)
        part_models[pid] = {
            "id": f"whale-chan-{pid}",
            "name": pid,
            "pivot": pivot,
            "defaultFrameId": "f0",
            "frames": frames_map,
        }
        print(
            f"  part {pid:10s}: {pw:2d}x{pd:2d}x{ph:2d}, voxels={len(vlist):4d}, "
            f"pivot=({px:.3f}, {py:.3f}, {pz:.3f}), world=({wx:.2f}, {wy:.2f}, {wz:.2f})"
        )

    bx, by, bz = world_pivots["body"]
    hx, hy, hz = world_pivots["head"]

    parent_of = {
        "body": None,
        "leg_l": "body",
        "leg_r": "body",
        "arm_l": "body",
        "arm_r": "body",
        "tail": "body",
        "head": "body",
        "hair_back": "head",
    }

    parts = []
    for pid in ["body", "leg_l", "leg_r", "arm_l", "arm_r", "tail", "head", "hair_back"]:
        if pid not in part_models:
            continue
        wx, wy, wz = world_pivots[pid]
        par = parent_of[pid]
        if par is None:
            ox, oy, oz = wx, wy, wz
        elif par == "head":
            ox, oy, oz = wx - hx, wy - hy, wz - hz
        else:
            ox, oy, oz = wx - bx, wy - by, wz - bz

        parts.append(
            {
                "id": pid,
                **({"parentId": par} if par else {}),
                "offset": {"x": round(ox, 3), "y": round(oy, 3), "z": round(oz, 3)},
                "zBias": 0,
                "model": part_models[pid],
            }
        )

    return parts


def build_clips():
    idle_breath = {
        "id": "idle-breath",
        "name": "待机呼吸 · Idle",
        "mode": "loop",
        "durationMs": 2600,
        "blendInMs": 160,
        "blendOutMs": 160,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.18, "ease": "easeInOutSine"},
            {"t": 0.25, "dx": 0, "dy": 0, "tilt": 0.008, "scaleX": 0.996, "scaleY": 1.006, "stretchZ": 1.008, "yaw": 0.21, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 0.992, "scaleY": 1.012, "stretchZ": 1.016, "yaw": 0.24, "ease": "easeInOutSine"},
            {"t": 0.75, "dx": 0, "dy": 0, "tilt": -0.008, "scaleX": 0.996, "scaleY": 1.006, "stretchZ": 1.008, "yaw": 0.21, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.18, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "head": [
                {"t": 0, "roll": -0.05, "pitch": 0, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.05, "pitch": 0.035, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 0.70, "roll": 0.015, "pitch": 0.023, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 0.74, "roll": 0.0, "pitch": 0.018, "frameId": "f1_blink", "ease": "easeInOutSine"},
                {"t": 0.81, "roll": -0.02, "pitch": 0.012, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 1, "roll": -0.05, "pitch": 0, "frameId": "f0", "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "pitch": 0.02, "roll": 0.025, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.025, "roll": -0.025, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.02, "roll": 0.025, "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "roll": 0.05, "pitch": -0.04, "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.12, "pitch": 0.04, "ease": "easeInOutSine"},
                {"t": 1, "roll": 0.05, "pitch": -0.04, "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "roll": -0.05, "pitch": 0.04, "ease": "easeInOutSine"},
                {"t": 0.5, "roll": -0.12, "pitch": -0.04, "ease": "easeInOutSine"},
                {"t": 1, "roll": -0.05, "pitch": 0.04, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.24, "pitch": -0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.24, "pitch": 0.05, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.24, "pitch": -0.05, "ease": "easeInOutSine"},
            ],
        },
    }

    walk_bounce = {
        "id": "walk-bounce",
        "name": "元气小碎步 · Walk",
        "mode": "loop",
        "durationMs": 880,
        "blendInMs": 120,
        "blendOutMs": 120,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": -0.03, "scaleX": 1.03, "scaleY": 0.97, "stretchZ": 0.99, "yaw": 0.18, "ease": "easeInOutSine"},
            {"t": 0.25, "dx": 0, "dy": -1.4, "tilt": 0, "scaleX": 0.98, "scaleY": 1.025, "stretchZ": 1.02, "yaw": 0.20, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "tilt": 0.03, "scaleX": 1.03, "scaleY": 0.97, "stretchZ": 0.99, "yaw": 0.18, "ease": "easeInOutSine"},
            {"t": 0.75, "dx": 0, "dy": -1.4, "tilt": 0, "scaleX": 0.98, "scaleY": 1.025, "stretchZ": 1.02, "yaw": 0.16, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": -0.03, "scaleX": 1.03, "scaleY": 0.97, "stretchZ": 0.99, "yaw": 0.18, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "body": [
                {"t": 0, "yaw": -0.05, "twistYaw": -0.14, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.05, "twistYaw": 0.14, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.05, "twistYaw": -0.14, "ease": "easeInOutSine"},
            ],
            "leg_l": [
                {"t": 0, "pitch": -0.52, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": 0.42, "ease": "easeInOutSine"},
                {"t": 1, "pitch": -0.52, "ease": "easeInOutSine"},
            ],
            "leg_r": [
                {"t": 0, "pitch": 0.42, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.52, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.42, "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "pitch": 0.42, "roll": 0.12, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.42, "roll": 0.12, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.42, "roll": 0.12, "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "pitch": -0.42, "roll": -0.12, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": 0.42, "roll": -0.12, "ease": "easeInOutSine"},
                {"t": 1, "pitch": -0.42, "roll": -0.12, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0, "pitch": 0.045, "roll": 0.04, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.035, "roll": -0.04, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.045, "roll": 0.04, "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "pitch": 0.0, "roll": -0.045, "ease": "easeInOutSine"},
                {"t": 0.25, "pitch": 0.075, "roll": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": 0.0, "roll": 0.045, "ease": "easeInOutSine"},
                {"t": 0.75, "pitch": 0.075, "roll": 0.0, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.0, "roll": -0.045, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.28, "pitch": -0.06, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.28, "pitch": 0.05, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.28, "pitch": -0.06, "ease": "easeInOutSine"},
            ],
        },
    }

    friendly_wave = {
        "id": "whale-chan:wave",
        "name": "元气招手 · Friendly Wave",
        "mode": "loop",
        "durationMs": 1800,
        "blendInMs": 160,
        "blendOutMs": 160,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": -0.03, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.16, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "tilt": 0.03, "scaleX": 0.992, "scaleY": 1.01, "stretchZ": 1.012, "yaw": 0.16, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": -0.03, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.16, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "body": [
                {"t": 0, "twistYaw": -0.06, "ease": "easeInOutSine"},
                {"t": 0.5, "twistYaw": 0.06, "ease": "easeInOutSine"},
                {"t": 1, "twistYaw": -0.06, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0, "roll": 0.11, "yaw": -0.08, "pitch": -0.03, "frameId": "f2_happy", "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.07, "yaw": -0.05, "pitch": 0.0, "frameId": "f2_happy", "ease": "easeInOutSine"},
                {"t": 1, "roll": 0.11, "yaw": -0.08, "pitch": -0.03, "frameId": "f2_happy", "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "roll": -2.0, "pitch": -0.22, "ease": "easeInOutSine"},
                {"t": 0.25, "roll": -2.38, "pitch": -0.22, "ease": "easeInOutSine"},
                {"t": 0.5, "roll": -1.78, "pitch": -0.22, "ease": "easeInOutSine"},
                {"t": 0.75, "roll": -2.38, "pitch": -0.22, "ease": "easeInOutSine"},
                {"t": 1, "roll": -2.0, "pitch": -0.22, "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "roll": 0.14, "pitch": 0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.20, "pitch": -0.02, "ease": "easeInOutSine"},
                {"t": 1, "roll": 0.14, "pitch": 0.05, "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "roll": -0.04, "pitch": 0.025, "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.04, "pitch": -0.015, "ease": "easeInOutSine"},
                {"t": 1, "roll": -0.04, "pitch": 0.025, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.26, "pitch": -0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.26, "pitch": 0.05, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.26, "pitch": -0.05, "ease": "easeInOutSine"},
            ],
        },
    }

    happy_hop = {
        "id": "whale-chan:happy-hop",
        "name": "元气欢呼跳 · Happy Hop",
        "mode": "loop",
        "durationMs": 1400,
        "blendInMs": 140,
        "blendOutMs": 160,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.18, "ease": "easeOutCubic"},
            {"t": 0.18, "dx": 0, "dy": 0, "tilt": -0.02, "scaleX": 1.09, "scaleY": 0.89, "stretchZ": 0.92, "yaw": 0.16, "ease": "easeOutCubic"},
            {"t": 0.44, "dx": 0, "dy": -5.5, "tilt": 0.035, "scaleX": 0.94, "scaleY": 1.06, "stretchZ": 1.04, "yaw": 0.24, "ease": "easeInOutSine"},
            {"t": 0.70, "dx": 0, "dy": 0, "tilt": -0.02, "scaleX": 1.06, "scaleY": 0.94, "stretchZ": 0.95, "yaw": 0.18, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.18, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "head": [
                {"t": 0, "pitch": 0, "roll": 0, "frameId": "f0", "ease": "easeOutCubic"},
                {"t": 0.18, "pitch": 0.10, "roll": -0.04, "frameId": "f0", "ease": "easeOutCubic"},
                {"t": 0.44, "pitch": -0.10, "roll": 0.06, "frameId": "f2_happy", "ease": "easeInOutSine"},
                {"t": 0.70, "pitch": 0.06, "roll": -0.03, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0, "roll": 0, "frameId": "f0", "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "roll": 0.06, "pitch": 0, "ease": "easeOutCubic"},
                {"t": 0.18, "roll": 0.12, "pitch": 0.25, "ease": "easeOutCubic"},
                {"t": 0.44, "roll": 1.85, "pitch": -0.22, "ease": "easeInOutSine"},
                {"t": 0.70, "roll": 0.24, "pitch": 0.10, "ease": "easeInOutSine"},
                {"t": 1, "roll": 0.06, "pitch": 0, "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "roll": -0.06, "pitch": 0, "ease": "easeOutCubic"},
                {"t": 0.18, "roll": -0.12, "pitch": 0.25, "ease": "easeOutCubic"},
                {"t": 0.44, "roll": -1.85, "pitch": -0.22, "ease": "easeInOutSine"},
                {"t": 0.70, "roll": -0.24, "pitch": 0.10, "ease": "easeInOutSine"},
                {"t": 1, "roll": -0.06, "pitch": 0, "ease": "easeInOutSine"},
            ],
            "leg_l": [
                {"t": 0, "pitch": 0, "ease": "easeOutCubic"},
                {"t": 0.18, "pitch": -0.12, "ease": "easeOutCubic"},
                {"t": 0.44, "pitch": 0.30, "ease": "easeInOutSine"},
                {"t": 0.70, "pitch": -0.06, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0, "ease": "easeInOutSine"},
            ],
            "leg_r": [
                {"t": 0, "pitch": 0, "ease": "easeOutCubic"},
                {"t": 0.18, "pitch": -0.12, "ease": "easeOutCubic"},
                {"t": 0.44, "pitch": -0.24, "ease": "easeInOutSine"},
                {"t": 0.70, "pitch": -0.06, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0, "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "pitch": 0, "ease": "easeInOutSine"},
                {"t": 0.44, "pitch": 0.07, "ease": "easeInOutSine"},
                {"t": 0.70, "pitch": 0.13, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": 0, "pitch": 0, "ease": "easeInOutSine"},
                {"t": 0.44, "yaw": -0.34, "pitch": -0.08, "ease": "easeInOutSine"},
                {"t": 0.70, "yaw": 0.32, "pitch": 0.06, "ease": "easeInOutSine"},
                {"t": 1, "yaw": 0, "pitch": 0, "ease": "easeInOutSine"},
            ],
        },
    }

    turnaround_showcase = {
        "id": "turnaround-showcase",
        "name": "360° 展示旋转 · Showcase",
        "mode": "loop",
        "durationMs": 4800,
        "blendInMs": 160,
        "blendOutMs": 160,
        "spinYawTurns": 1,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.0, "yaw": 0, "ease": "linear"},
            {"t": 0.5, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.015, "yaw": 0, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.0, "yaw": 0, "ease": "linear"},
        ],
        "partTracks": {
            "hair_back": [
                {"t": 0, "pitch": 0.02, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.02, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.02, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.16, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.16, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.16, "ease": "easeInOutSine"},
            ],
        },
    }

    return {
        "idle-breath": idle_breath,
        "walk-bounce": walk_bounce,
        "whale-chan:wave": friendly_wave,
        "whale-chan:happy-hop": happy_hop,
        "turnaround-showcase": turnaround_showcase,
    }


def main():
    print("Carving 48x38x64 true-color 3-view Whale-chan from reference-turnaround.jpg...")
    occ, tail_occ, rgba_vol = build_carved_volume()
    parts = partition_into_parts(occ, tail_occ, rgba_vol)
    clips = build_clips()

    rig = {
        "id": "whale-chan",
        "name": "深蓝鲸鱼娘 (Whale-chan)",
        "parts": parts,
        "clips": clips,
    }

    bundle = {
        "schemaVersion": 1,
        "kind": "voxlet-asset",
        "meta": {
            "id": "whale-chan",
            "name": "深蓝鲸鱼娘 (Whale-chan)",
            "version": "2.0.0",
            "author": "Voxlet Studio (true-color 3-view sculpt from community reference)",
            "license": "CC-BY-NC-SA-4.0",
            "tags": ["anime", "chibi", "maid", "whale-chan", "true-color", "multi-part"],
            "description": (
                "High-resolution (48x38x64) true-color 3-view carved DeepSeek Whale-chan "
                "with 8 articulated parts and reusable motions. Attribution: TreapGoGo/deepseek-whale-girl & Neko3000/deepseek-whalechan."
            ),
            "preview": "assets/characters/whale-chan/preview.png",
        },
        "rig": rig,
        "clips": clips,
        "defaultClipId": "idle-breath",
    }

    with open(ASSET_DIR / "voxlet.json", "w", encoding="utf-8") as f:
        json.dump(bundle, f, ensure_ascii=False, indent=2)

    motions_dir = REPO_ROOT / "assets" / "motions"
    motions_dir.mkdir(parents=True, exist_ok=True)
    reusable = [
        ("idle-breath.motion.json", clips["idle-breath"], ["body", "head", "hair_back", "tail", "arm_l", "arm_r"], ["idle", "breathing", "reusable"]),
        ("walk-bounce.motion.json", clips["walk-bounce"], ["body", "head", "leg_l", "leg_r", "arm_l", "arm_r", "tail", "hair_back"], ["walk", "cycle", "reusable"]),
        ("turnaround-showcase.motion.json", clips["turnaround-showcase"], ["body", "hair_back", "tail"], ["turntable", "showcase", "360"]),
    ]
    for fname, clip, exp_parts, tags in reusable:
        mb = {
            "schemaVersion": 1,
            "kind": "voxlet-motion",
            "meta": {"id": clip["id"], "name": clip["name"], "version": "1.0.0", "author": "Voxlet Studio", "license": "MIT", "tags": tags},
            "clip": clip,
            "expectedParts": exp_parts,
        }
        with open(motions_dir / fname, "w", encoding="utf-8") as f:
            json.dump(mb, f, ensure_ascii=False, indent=2)

    registry = {
        "schemaVersion": 1,
        "updatedAt": "2026-12-09",
        "assets": [
            {
                "id": "whale-chan",
                "name": "深蓝鲸鱼娘 (Whale-chan)",
                "kind": "asset",
                "path": "assets/characters/whale-chan/voxlet.json",
                "tags": ["anime", "chibi", "maid", "whale-chan", "true-color", "multi-part"],
                "author": "Voxlet Studio",
                "preview": "assets/characters/whale-chan/preview.png",
                "dimensions": {"width": W, "depth": D, "height": H},
            }
        ],
        "motions": [
            {
                "id": clip["id"],
                "name": clip["name"],
                "kind": "motion",
                "path": f"assets/motions/{fname}",
                "tags": tags,
                "author": "Voxlet Studio",
            }
            for fname, clip, _ep, tags in reusable
        ],
    }
    with open(REPO_ROOT / "assets" / "registry.json", "w", encoding="utf-8") as f:
        json.dump(registry, f, ensure_ascii=False, indent=2)
        f.write("\n")

    print("Done! Wrote high-res voxlet.json, reusable motions, and registry.json.")


if __name__ == "__main__":
    main()
