#!/usr/bin/env python3
"""
Path 2 Flagship Modular 2-Bone IK Sculptor for Q-Chibi DeepSeek Whale-chan.

Builds `assets/characters/whale-chan-ik/voxlet.json` using:
  - 8 clean independently modeled parts (no chopped static statue seams)
  - Analytic 2-bone IK limbs (leg_l/r, arm_l/r) with horizontal flat slices
  - Progressive spine twist (twistYaw) on body
  - 4 pixel-art facial expression frames on head (f0, f1_blink, f2_happy, f3_focused)
  - 5 continuous loop clips grounded cleanly with zero-seam joints
"""

from __future__ import annotations

import base64
import json
from pathlib import Path
from typing import Callable

ROOT = Path(__file__).resolve().parents[3]
OUT_DIR = Path(__file__).resolve().parent

# --- Rich 3-tone DeepSeek Whale-chan palette ---
C_HAIR_DARK = (15, 44, 112, 255)
C_HAIR_BASE = (30, 102, 218, 255)
C_HAIR_MID = (52, 144, 245, 255)
C_HAIR_HI = (118, 198, 252, 255)
C_HAIR_CYAN = (66, 196, 236, 255)
C_HAIR_TIP = (138, 236, 248, 255)

C_NAVY_DARK = (16, 23, 46, 255)
C_NAVY_BASE = (26, 39, 76, 255)
C_NAVY_HI = (44, 64, 112, 255)

C_WHITE_SHADE = (206, 216, 234, 255)
C_WHITE_BASE = (242, 246, 254, 255)
C_WHITE_PURE = (255, 255, 255, 255)

C_GOLD = (232, 188, 92, 255)
C_RIBBON = (34, 120, 232, 255)

C_SKIN_SHADE = (224, 184, 172, 255)
C_SKIN_BASE = (246, 216, 202, 255)
C_SKIN_BLUSH = (240, 156, 172, 255)
C_MOUTH = (212, 112, 126, 255)
C_MOUTH_OPEN = (182, 76, 98, 255)

C_LASH = (28, 18, 34, 255)
C_EYE_DARK = (18, 86, 158, 255)
C_EYE_CYAN = (56, 204, 232, 255)
C_EYE_AQUA = (134, 242, 252, 255)

C_FIN_DARK = (20, 56, 128, 255)
C_FIN_BASE = (36, 98, 202, 255)
C_FIN_INNER = (176, 226, 248, 255)


def make_grid(w: int, d: int, h: int) -> list[list[list[tuple[int, int, int, int] | None]]]:
    return [[[None for _ in range(w)] for _ in range(d)] for _ in range(h)]


def set_vx(grid, x: int, y: int, z: int, color: tuple[int, int, int, int]) -> None:
    h = len(grid)
    d = len(grid[0])
    w = len(grid[0][0])
    if 0 <= x < w and 0 <= y < d and 0 <= z < h:
        grid[z][y][x] = color


def encode_grid(grid) -> dict:
    h = len(grid)
    d = len(grid[0])
    w = len(grid[0][0])
    buf = bytearray(w * d * h * 4)
    for z in range(h):
        for y in range(d):
            for x in range(w):
                c = grid[z][y][x]
                if c is None:
                    continue
                # Subtle contact AO: dim lower/inner undersides slightly for crisp depth
                ao = 0.93 if z == 0 else (0.97 if grid[max(0, z - 1)][y][x] is None else 1.0)
                idx = ((z * d + y) * w + x) * 4
                buf[idx] = max(0, min(255, round(c[0] * ao)))
                buf[idx + 1] = max(0, min(255, round(c[1] * ao)))
                buf[idx + 2] = max(0, min(255, round(c[2] * ao)))
                buf[idx + 3] = c[3]
    return {
        "kind": "rgba-slices",
        "dimensions": {"width": w, "depth": d, "height": h},
        "rgbaBase64": base64.b64encode(bytes(buf)).decode("ascii"),
    }


def build_body() -> tuple[dict, int, int, int]:
    """Build 18x16x14 maid dress, whale apron, collar, chest bow, and back bow."""
    w, d, h = 18, 16, 14
    g = make_grid(w, d, h)
    cx, cy = 8.5, 8.0

    for z in range(h):
        # Taper A-line skirt (z=0..6) -> cinched waist (z=7..9) -> chest & shoulders (z=10..13)
        if z <= 6:
            t = z / 6.0
            rx = 7.4 - 2.3 * t
            ry = 6.2 - 1.9 * t
        elif z <= 9:
            rx = 4.9 + (z - 7) * 0.45
            ry = 4.1 + (z - 7) * 0.25
        else:
            rx = 6.2 - (z - 12) * 0.6 if z >= 12 else 6.0
            ry = 4.5 - (z - 12) * 0.4 if z >= 12 else 4.5

        for y in range(d):
            for x in range(w):
                dx = (x - cx) / max(1.0, rx)
                dy = (y - cy) / max(1.0, ry)
                r2 = dx * dx + dy * dy
                if r2 > 1.0:
                    continue

                # Default dress material with subtle top/rim highlighting
                if y >= cy + ry * 0.55:
                    col = C_NAVY_HI
                elif y <= cy - ry * 0.55:
                    col = C_NAVY_DARK
                else:
                    col = C_NAVY_BASE

                # Skirt ruffled white lace hem at z=0..1 + gold trim at z=2
                if z <= 1 and r2 > 0.45:
                    # Slight scalloped ruffle wave
                    if (x + y) % 2 == 0 or z == 1:
                        col = C_WHITE_BASE if y >= cy else C_WHITE_SHADE
                elif z == 2 and r2 > 0.72 and y >= cy - 1.5:
                    col = C_GOLD

                # Rounded front white apron (z=1..10)
                if 1 <= z <= 10 and y >= cy + ry * 0.48:
                    apron_hw = 4.2 if z <= 5 else 2.8
                    if abs(x - cx) <= apron_hw:
                        col = C_WHITE_PURE if z >= 6 else C_WHITE_BASE
                        # Apron shoulder straps up to z=11
                if 8 <= z <= 11 and y >= cy + ry * 0.35 and 2.1 <= abs(x - cx) <= 3.4:
                    col = C_WHITE_BASE

                # Gold waist buttons on bodice
                if z == 7 and y >= cy + ry * 0.65 and abs(abs(x - cx) - 2.5) <= 0.6:
                    col = C_GOLD

                # White Peter-Pan collar + neck ring (z=11..13)
                if z == 12 and abs(x - cx) <= 4.8 and y >= cy - 1.2:
                    col = C_WHITE_BASE
                if z == 13 and abs(x - cx) <= 2.4 and abs(y - cy) <= 2.2:
                    col = C_SKIN_BASE

                set_vx(g, x, y, z, col)

    # Crisp pixel-art DeepSeek whale emblem centered on the front apron (z=3..5, x=7..10)
    whale_px = [
        (7, 4), (8, 4), (9, 4), (10, 4), (11, 4),
        (8, 5), (9, 5), (10, 5),
        (8, 3), (9, 3), (10, 3),
        (11, 5), (11, 3),
    ]
    for wx, wz in whale_px:
        for wy in range(d - 1, -1, -1):
            if g[wz][wy][wx] is not None:
                set_vx(g, wx, wy, wz, C_RIBBON)
                break

    # Royal-blue front chest ribbon tie (z=10..11)
    for wz in (10, 11):
        for wx in (8, 9):
            for wy in range(d - 1, -1, -1):
                if g[wz][wy][wx] is not None:
                    set_vx(g, wx, wy, wz, C_RIBBON)
                    break

    # 3D sculpted white maid back bow (y=0..3, z=5..9)
    for wz in (7, 8):
        for wx in range(5, 13):
            if abs(wx - 8.5) >= 1.2 or wz == 8:
                set_vx(g, wx, 2, wz, C_WHITE_BASE)
                set_vx(g, wx, 1, wz, C_WHITE_SHADE if abs(wx - 8.5) > 2.2 else C_WHITE_PURE)
    # Center knot
    set_vx(g, 8, 1, 7, C_WHITE_PURE)
    set_vx(g, 9, 1, 7, C_WHITE_PURE)
    # Hanging bow ribbons
    for wz in (4, 5, 6):
        set_vx(g, 6, 1, wz, C_WHITE_SHADE)
        set_vx(g, 11, 1, wz, C_WHITE_SHADE)

    return encode_grid(g), w, d, h


def build_leg_strip() -> dict:
    """5x5x10 leg cross-section strip: z=9 thigh -> z=3..7 white sock -> z=0..2 Mary-Jane shoe."""
    w, d, h = 5, 5, 10
    g = make_grid(w, d, h)
    cx, cy = 2.0, 2.0
    for z in range(h):
        for y in range(d):
            for x in range(w):
                dx, dy = abs(x - cx), abs(y - cy)
                if z >= 8:
                    # Thigh
                    if dx <= 1.2 and dy <= 1.2 and (dx + dy) <= 2.0:
                        set_vx(g, x, y, z, C_SKIN_BASE if y >= 2 else C_SKIN_SHADE)
                elif z == 7:
                    # Lace cuff at top of sock
                    if dx <= 1.3 and dy <= 1.3 and (dx + dy) <= 2.1:
                        set_vx(g, x, y, z, C_NAVY_HI if (x + y) % 2 == 0 else C_WHITE_BASE)
                elif z >= 3:
                    # White knee-high sock
                    if dx <= 1.15 and dy <= 1.15 and (dx + dy) <= 1.9:
                        set_vx(g, x, y, z, C_WHITE_BASE if y >= 2 else C_WHITE_SHADE)
                elif z == 2:
                    # Mary-Jane strap + shoe collar
                    if 1 <= x <= 3 and 1 <= y <= 4:
                        set_vx(g, x, y, z, C_WHITE_PURE if y == 3 else C_NAVY_BASE)
                else:
                    # Cute rounded navy shoe protruding forward (+y=4)
                    if 1 <= x <= 3 and 1 <= y <= 4:
                        if (x in (1, 3) and y in (1, 4)) and z == 1:
                            continue
                        col = C_NAVY_DARK if z == 0 else C_NAVY_HI if y == 4 else C_NAVY_BASE
                        set_vx(g, x, y, z, col)
    return encode_grid(g)


def build_arm_strip() -> dict:
    """5x5x10 arm strip: z=7..9 puff sleeve -> z=4..6 sleeve -> z=2..3 white cuff -> z=0..1 peach hand."""
    w, d, h = 5, 5, 10
    g = make_grid(w, d, h)
    cx, cy = 2.0, 2.0
    for z in range(h):
        for y in range(d):
            for x in range(w):
                dx, dy = abs(x - cx), abs(y - cy)
                if z >= 7:
                    # Rounded puff sleeve
                    if dx <= 1.6 and dy <= 1.6 and (dx + dy) <= 2.5:
                        set_vx(g, x, y, z, C_NAVY_HI if y >= 2 else C_NAVY_BASE)
                elif z >= 4:
                    # Fitted sleeve
                    if dx <= 1.15 and dy <= 1.15 and (dx + dy) <= 1.9:
                        set_vx(g, x, y, z, C_NAVY_BASE if y >= 2 else C_NAVY_DARK)
                elif z >= 2:
                    # Crisp white cuff
                    if dx <= 1.3 and dy <= 1.3 and (dx + dy) <= 2.1:
                        set_vx(g, x, y, z, C_WHITE_PURE if z == 3 else C_WHITE_BASE)
                else:
                    # Cute warm peach hand
                    if dx <= 1.0 and dy <= 1.0:
                        set_vx(g, x, y, z, C_SKIN_BASE if y >= 2 else C_SKIN_SHADE)
    return encode_grid(g)


def build_tail() -> tuple[dict, dict, tuple[float, float, float]]:
    """Build 14x14x11 curved whale tail + 2-voxel-thick two-lobed fluke, with exact root pivot."""
    w, d, h = 14, 14, 11
    g = make_grid(w, d, h)
    cx = 6.5

    # Stem extending back from y=13 (front attachment under bow) curving smoothly down & up to y=3..5
    stem_pts = [
        (y, 2.8 + 0.09 * ((y - 8.5) ** 2), 1.8 if y >= 9 else 1.45)
        for y in range(4, 14)
    ]
    for y in range(d):
        for x in range(w):
            for z in range(h):
                hit = False
                is_under = False
                for sy, sz, rad in stem_pts:
                    dy = (y - sy) * 0.9
                    dz = z - sz
                    dx = x - cx
                    if dx * dx + dy * dy + dz * dz <= rad * rad:
                        hit = True
                        if dz < -0.15:
                            is_under = True
                        break
                if hit:
                    set_vx(g, x, y, z, C_FIN_INNER if is_under else (C_FIN_BASE if z >= 3 else C_FIN_DARK))

    # Upward curved tip + 2-voxel-thick symmetric whale fluke (z=5..10, y=1..6)
    for z in range(5, 11):
        u = (z - 5) / 5.0
        # Fluke splits cleanly into two swept lobes at the top
        if z <= 6:
            half_span = 1.6 + u * 2.5
            gap = 0.0
        else:
            half_span = 3.2 + u * 2.8
            gap = 0.8 + (u - 0.35) * 3.0
        cy_fluke = 4.2 - u * 1.4
        for y in range(1, 7):
            if abs(y - cy_fluke) > 1.15:  # 2-to-3 voxels thick in Y so zero 45deg holes!
                continue
            for x in range(w):
                ax = abs(x - cx)
                if gap <= ax <= half_span:
                    set_vx(g, x, y, z, C_FIN_BASE if y <= cy_fluke else C_FIN_INNER)

    # Compute exact pivot on frontmost root voxels (y >= d - 2)
    front = [(x, y, z) for z in range(h) for y in range(d - 2, d) for x in range(w) if g[z][y][x] is not None]
    ax = sum(v[0] for v in front) / len(front)
    ay = sum(v[1] for v in front) / len(front)
    az = sum(v[2] for v in front) / len(front)
    pivot = {"x": round((ax + 0.5) / w, 4), "y": round((ay + 0.5) / d, 4), "z": round((az + 0.5) / h, 4)}
    world_piv = ((ax + 0.5) - w * 0.5, (ay + 0.5) - d * 0.5, az + 0.5)  # relative to grid center
    return encode_grid(g), pivot, world_piv


def build_head_frames() -> dict[str, dict]:
    """Build 26x20x21 chibi anime head with 4 pixel-art facial expression frames."""
    w, d, h = 26, 20, 21
    cx, cy = 12.5, 10.0

    def make_base_head(expr: str) -> dict:
        g = make_grid(w, d, h)

        # 1. Rounded anime cranium & jaw (z=1..16, x centered 16 wide, y=4..17)
        for z in range(1, 17):
            if z <= 3:
                t = (3 - z) / 3.0
                rx = 7.8 - 1.6 * t
                ry = 6.4 - 1.2 * t
            elif z <= 12:
                rx = 8.2
                ry = 6.9
            else:
                t = (z - 12) / 4.0
                rx = 8.2 - 2.6 * (t * t)
                ry = 6.9 - 2.2 * (t * t)

            for y in range(d):
                for x in range(w):
                    dx = (x - cx) / rx
                    dy = (y - cy) / ry
                    if dx * dx + dy * dy > 1.0:
                        continue

                    # Back/top crown is hair; lower front oval is fair peach face!
                    is_face_front = (y >= 13.5) and (1 <= z <= 12) and (abs(x - cx) <= 6.8)
                    if z >= 12 and y >= 14.0:
                        # Forehead hairline arch
                        is_face_front = abs(x - cx) <= 4.5 and z <= 12
                    if is_face_front:
                        col = C_SKIN_SHADE if z <= 2 else C_SKIN_BASE
                    else:
                        if z >= 14:
                            col = C_HAIR_HI if y >= 10 else C_HAIR_MID
                        elif z >= 9:
                            col = C_HAIR_MID if y >= 10 else C_HAIR_BASE
                        else:
                            col = C_HAIR_BASE if y >= 7 else C_HAIR_DARK
                    set_vx(g, x, y, z, col)

        # 2. Front bangs + framing cheek side-locks (M-shaped sculpted strands, NOT a flat bar!)
        # Crown dome hair (z=13..16)
        for z in range(13, 17):
            for x in range(5, 21):
                ax = abs(x - cx)
                for y in (15, 16, 17):
                    if ax <= 7.8 and (z <= 14 or ax <= 6.2):
                        col = C_HAIR_MID if z >= 15 else C_HAIR_BASE
                        set_vx(g, x, y, z, col)

        # Tapered M-shaped vertical forehead strands hanging down onto y=16..17 (z=8..13)
        bang_strands = {
            5: 8, 6: 9,        # left temple lock
            7: 11, 8: 12,      # arched over left eye
            9: 12, 10: 11,
            11: 10, 12: 9,     # crisp center V point between eyes
            13: 9, 14: 10,
            15: 11, 16: 12,    # arched over right eye
            17: 12, 18: 11,
            19: 9, 20: 8,      # right temple lock
        }
        for bx, min_bz in bang_strands.items():
            for bz in range(min_bz, 14):
                col = C_HAIR_HI if bz == 12 else (C_HAIR_MID if bz >= 10 else C_HAIR_CYAN)
                set_vx(g, bx, 16, bz, col)
                if bz >= min_bz + 1 or bx in (5, 6, 12, 13, 19, 20):
                    set_vx(g, bx, 17, bz, C_HAIR_BASE if bz == min_bz else col)

        # Cheek framing side locks (x=4..6 and x=19..21, z=0..12) with cyan ombré tips!
        for z in range(0, 13):
            col = C_HAIR_TIP if z <= 2 else (C_HAIR_CYAN if z <= 5 else (C_HAIR_MID if z <= 9 else C_HAIR_BASE))
            for lx in (4, 5, 20, 21):
                for ly in range(10, 16):
                    if z <= 1 and lx in (4, 21):
                        continue
                    set_vx(g, lx, ly, z, col)
            if z >= 3:
                set_vx(g, 6, 15, z, col)
                set_vx(g, 19, 15, z, col)

        # 3. White ruffled maid headdress arch (z=14..18, y=10..15)
        for z in range(14, 19):
            t = (z - 14) / 4.0
            span = 8.4 - t * 3.8
            for x in range(w):
                ax = abs(x - cx)
                if ax <= span and (z <= 17 or ax <= 4.2):
                    for y in (11, 12, 13, 14):
                        # Scalloped lace silhouette on front row
                        if y == 14 and z in (15, 17) and x % 2 == 0:
                            continue
                        col = C_WHITE_PURE if z >= 16 else C_WHITE_BASE
                        if z in (16, 17) and ax <= 1.2 and y >= 13:
                            col = C_RIBBON  # tiny blue ribbon gem on headband
                        set_vx(g, x, y, z, col)

        # 4. Sculpted 2px-thick royal-blue ahoge on top (z=17..20)
        ahoge = [
            (12, 17), (13, 17),
            (12, 18), (13, 18),
            (11, 19), (12, 19),
            (10, 20), (11, 20),
        ]
        for ax_p, az_p in ahoge:
            set_vx(g, ax_p, 11, az_p, C_HAIR_MID)
            set_vx(g, ax_p, 12, az_p, C_HAIR_HI)

        # 5. Pair of 2-to-3-voxel-thick whale-fin ears protruding symmetrically (z=7..11)
        for side in (-1, 1):
            for step_i in range(5):
                # Sweep outward & slightly upward & back
                ex = round(cx + side * (8.0 + step_i * 0.9))
                ez_base = 8.5 + step_i * 0.45
                ey_mid = 10.0 - step_i * 0.4
                thick_z = 2.0 - step_i * 0.28
                for dz in (-2, -1, 0, 1, 2):
                    if abs(dz) > thick_z:
                        continue
                    ez = round(ez_base + dz)
                    for ey in (round(ey_mid) - 1, round(ey_mid), round(ey_mid) + 1):
                        col = C_FIN_INNER if dz < 0 else (C_FIN_BASE if step_i >= 2 else C_FIN_DARK)
                        set_vx(g, ex, ey, ez, col)

        # 6. Paint pixel-art facial expression on the front face surface!
        def paint_face(pts: list[tuple[int, int]], col: tuple[int, int, int, int]) -> None:
            for fx, fz in pts:
                # Find frontmost skin voxel at (fx, fz) under bangs
                for fy in range(16, 11, -1):
                    if g[fz][fy][fx] in (C_SKIN_BASE, C_SKIN_SHADE, C_SKIN_BLUSH, C_WHITE_PURE):
                        set_vx(g, fx, fy, fz, col)
                        break

        # Soft cheek blush (universal)
        blush_col = C_SKIN_BLUSH
        paint_face([(7, 4), (8, 4), (17, 4), (18, 4)], blush_col)

        if expr == "f0":
            # Crisp 3x4 anime eyes (left x=8..10, right x=15..17, z=5..8)
            for ex_l, ex_r in ((8, 17),):
                pass
            # Left eye (x=8..10) & Right eye (x=15..17)
            for bx in (8, 15):
                # Top eyelash (z=9 & outer corner z=8)
                paint_face([(bx, 9), (bx + 1, 9), (bx + 2, 9)], C_LASH)
                # Sclera corners + dark pupil
                paint_face([(bx, 8), (bx + 1, 8), (bx + 2, 8)], C_EYE_DARK)
                paint_face([(bx, 7), (bx + 1, 7), (bx + 2, 7)], C_EYE_CYAN)
                paint_face([(bx, 6), (bx + 1, 6), (bx + 2, 6)], C_EYE_AQUA)
            # Specular highlights + outer sclera
            paint_face([(8, 8), (15, 8)], C_WHITE_PURE)
            paint_face([(10, 6), (17, 6)], C_WHITE_PURE)
            paint_face([(7, 7), (7, 6), (18, 7), (18, 6)], C_WHITE_PURE)
            # Gentle cute smile
            paint_face([(12, 3), (13, 3)], C_MOUTH)

        elif expr == "f1_blink":
            # Relaxed closed lashes (︶ ︶)
            paint_face([(7, 7), (8, 6), (9, 6), (10, 6)], C_LASH)
            paint_face([(15, 6), (16, 6), (17, 6), (18, 7)], C_LASH)
            paint_face([(12, 3), (13, 3)], C_MOUTH)

        elif expr == "f2_happy":
            # Joyful curved smiling eyes (◠ ◠) + rosy extra blush + open smile
            paint_face([(7, 7), (8, 8), (9, 8), (10, 7)], C_LASH)
            paint_face([(15, 7), (16, 8), (17, 8), (18, 7)], C_LASH)
            paint_face([(6, 4), (7, 4), (8, 4), (17, 4), (18, 4), (19, 4)], C_SKIN_BLUSH)
            paint_face([(12, 3), (13, 3)], C_MOUTH_OPEN)
            paint_face([(12, 2), (13, 2)], C_MOUTH)

        elif expr == "f3_focused":
            # Focused half-lidded eyes with bright cyan glint
            for bx in (8, 15):
                paint_face([(bx, 8), (bx + 1, 8), (bx + 2, 8)], C_LASH)
                paint_face([(bx, 7), (bx + 1, 7), (bx + 2, 7)], C_EYE_DARK)
                paint_face([(bx, 6), (bx + 1, 6), (bx + 2, 6)], C_EYE_AQUA)
            paint_face([(9, 7), (16, 7)], C_WHITE_PURE)
            paint_face([(12, 3), (13, 3)], C_LASH)

        return encode_grid(g)

    return {
        "f0": make_base_head("f0"),
        "f1_blink": make_base_head("f1_blink"),
        "f2_happy": make_base_head("f2_happy"),
        "f3_focused": make_base_head("f3_focused"),
    }


def build_hair_back() -> dict:
    """Build 20x8x19 wavy cobalt->sky->aqua back hair curving cleanly flush against cranium."""
    w, d, h = 20, 8, 19
    g = make_grid(w, d, h)
    cx = 9.5
    for z in range(h):
        u = z / float(h - 1)  # 0 bottom tips .. 1 nape/crown
        half_w = 6.8 + (1.0 - u) * 2.3
        # Gentle S-curve flare: hugs head cleanly at top (y=4..7), flares back at bottom (y=0..4)
        y_center = 2.0 + u * 3.8
        col = C_HAIR_TIP if z <= 2 else (C_HAIR_CYAN if z <= 6 else (C_HAIR_MID if z <= 12 else C_HAIR_BASE))
        hi_col = C_HAIR_TIP if z <= 3 else (C_HAIR_HI if z >= 11 else C_HAIR_MID)
        shade_col = C_HAIR_CYAN if z <= 2 else (C_HAIR_BASE if z <= 6 else C_HAIR_DARK)
        for x in range(w):
            ax = abs(x - cx)
            if ax > half_w:
                continue
            # Scalloped wavy bottom tips + center notch clearing white back bow
            if z <= 2 and ((x % 3 == 0 and z == 0) or (ax <= 2.4 and z <= 2)):
                continue
            # Subtle vertical hair strand sheen ridges on back
            is_ridge = (int(round(abs(x - cx))) % 3 == 1) and (5 <= z <= 15)
            for y in range(d):
                if abs(y - y_center) > 2.0:
                    continue
                if y < y_center - 1.2 and ax > half_w - 1.5:
                    continue
                c = hi_col if (y <= y_center - 0.8 and is_ridge) else (shade_col if y > y_center + 0.8 else col)
                set_vx(g, x, y, z, c)
    return encode_grid(g)


def build_rig_and_clips():
    body_src, _, _, _ = build_body()
    leg_src = build_leg_strip()
    arm_src = build_arm_strip()
    tail_src, tail_pivot, tail_w_piv = build_tail()
    head_frames = build_head_frames()
    hair_src = build_hair_back()

    # Tail attachment on back of body right below white bow:
    # body local pivot is (0, 0, 0) at world (0, 0, 10.5). Back surface of skirt at z=5 (world z=15.5) is y ≈ -4.8.
    # Offset tail world pivot directly onto (0.0, -5.0, 4.6) relative to body!
    tail_offset = {"x": 0.0, "y": -4.2, "z": 4.6}

    parts = [
        {
            "id": "body",
            "offset": {"x": 0.0, "y": 0.0, "z": 10.5},
            "zBias": 0,
            "model": {
                "id": "whale-chan-ik-body",
                "name": "body",
                "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                "defaultFrameId": "f0",
                "frames": {"f0": body_src},
            },
        },
        {
            "id": "leg_l",
            "parentId": "body",
            "offset": {"x": -3.0, "y": 0.0, "z": 1.0},
            "zBias": 0,
            "limb": {
                "upperLength": 5.8,
                "lowerLength": 5.8,
                "restTarget": {"x": 0.0, "y": 0.3, "z": -10.8},
                "bendHint": {"x": 0.0, "y": 1.0, "z": 0.0},
                "samplesPerSegment": 7,
                "flatSlices": True,
            },
            "model": {
                "id": "whale-chan-ik-leg-l",
                "name": "leg_l",
                "pivot": {"x": 0.5, "y": 0.5, "z": 0.5},
                "defaultFrameId": "f0",
                "frames": {"f0": leg_src},
            },
        },
        {
            "id": "leg_r",
            "parentId": "body",
            "offset": {"x": 3.0, "y": 0.0, "z": 1.0},
            "zBias": 0,
            "limb": {
                "upperLength": 5.8,
                "lowerLength": 5.8,
                "restTarget": {"x": 0.0, "y": 0.3, "z": -10.8},
                "bendHint": {"x": 0.0, "y": 1.0, "z": 0.0},
                "samplesPerSegment": 7,
                "flatSlices": True,
            },
            "model": {
                "id": "whale-chan-ik-leg-r",
                "name": "leg_r",
                "pivot": {"x": 0.5, "y": 0.5, "z": 0.5},
                "defaultFrameId": "f0",
                "frames": {"f0": leg_src},
            },
        },
        {
            "id": "arm_l",
            "parentId": "body",
            "offset": {"x": -6.8, "y": 0.2, "z": 11.4},
            "zBias": 1,
            "limb": {
                "upperLength": 5.2,
                "lowerLength": 5.0,
                "restTarget": {"x": -1.8, "y": 0.5, "z": -8.2},
                "bendHint": {"x": -0.35, "y": -1.0, "z": -0.2},
                "samplesPerSegment": 6,
                "flatSlices": True,
            },
            "model": {
                "id": "whale-chan-ik-arm-l",
                "name": "arm_l",
                "pivot": {"x": 0.5, "y": 0.5, "z": 0.5},
                "defaultFrameId": "f0",
                "frames": {"f0": arm_src},
            },
        },
        {
            "id": "arm_r",
            "parentId": "body",
            "offset": {"x": 6.8, "y": 0.2, "z": 11.4},
            "zBias": 1,
            "limb": {
                "upperLength": 5.2,
                "lowerLength": 5.0,
                "restTarget": {"x": 1.8, "y": 0.5, "z": -8.2},
                "bendHint": {"x": 0.35, "y": -1.0, "z": -0.2},
                "samplesPerSegment": 6,
                "flatSlices": True,
            },
            "model": {
                "id": "whale-chan-ik-arm-r",
                "name": "arm_r",
                "pivot": {"x": 0.5, "y": 0.5, "z": 0.5},
                "defaultFrameId": "f0",
                "frames": {"f0": arm_src},
            },
        },
        {
            "id": "tail",
            "parentId": "body",
            "offset": tail_offset,
            "zBias": -1,
            "model": {
                "id": "whale-chan-ik-tail",
                "name": "tail",
                "pivot": tail_pivot,
                "defaultFrameId": "f0",
                "frames": {"f0": tail_src},
            },
        },
        {
            "id": "head",
            "parentId": "body",
            "offset": {"x": 0.0, "y": 0.2, "z": 13.0},
            "zBias": 0,
            "model": {
                "id": "whale-chan-ik-head",
                "name": "head",
                "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                "defaultFrameId": "f0",
                "frames": head_frames,
            },
        },
        {
            "id": "hair_back",
            "parentId": "head",
            "offset": {"x": 0.0, "y": -4.5, "z": 11.0},
            "zBias": -1,
            "model": {
                "id": "whale-chan-ik-hair-back",
                "name": "hair_back",
                "pivot": {"x": 0.5, "y": 0.85, "z": 0.84},
                "defaultFrameId": "f0",
                "frames": {"f0": hair_src},
            },
        },
    ]

    idle_breath = {
        "id": "idle-breath",
        "name": "待机呼吸 · IK Idle",
        "mode": "loop",
        "durationMs": 2600,
        "blendInMs": 160,
        "blendOutMs": 160,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.16, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 0.992, "scaleY": 1.012, "stretchZ": 1.018, "yaw": 0.22, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.16, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "body": [
                {"t": 0, "twistYaw": -0.04, "ease": "easeInOutSine"},
                {"t": 0.5, "twistYaw": 0.04, "ease": "easeInOutSine"},
                {"t": 1, "twistYaw": -0.04, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0, "roll": -0.05, "pitch": 0, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.05, "pitch": 0.035, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 0.70, "roll": 0.015, "pitch": 0.02, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 0.75, "roll": 0.0, "pitch": 0.015, "frameId": "f1_blink", "ease": "easeInOutSine"},
                {"t": 0.82, "roll": -0.02, "pitch": 0.01, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 1, "roll": -0.05, "pitch": 0, "frameId": "f0", "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "tx": -0.5, "ty": 0.3, "tz": 0.5, "ease": "easeInOutSine"},
                {"t": 1, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "tx": 0.5, "ty": 0.3, "tz": 0.5, "ease": "easeInOutSine"},
                {"t": 1, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "pitch": 0.02, "roll": 0.025, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.025, "roll": -0.025, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.02, "roll": 0.025, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.26, "pitch": -0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.26, "pitch": 0.05, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.26, "pitch": -0.05, "ease": "easeInOutSine"},
            ],
        },
    }

    walk_bounce = {
        "id": "walk-bounce",
        "name": "元气小碎步 · IK Walk",
        "mode": "loop",
        "durationMs": 840,
        "blendInMs": 120,
        "blendOutMs": 120,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": -0.025, "scaleX": 1.02, "scaleY": 0.98, "stretchZ": 0.99, "yaw": 0.16, "ease": "easeInOutSine"},
            {"t": 0.25, "dx": 0, "dy": -0.5, "tilt": 0, "scaleX": 0.99, "scaleY": 1.015, "stretchZ": 1.015, "yaw": 0.19, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "tilt": 0.025, "scaleX": 1.02, "scaleY": 0.98, "stretchZ": 0.99, "yaw": 0.16, "ease": "easeInOutSine"},
            {"t": 0.75, "dx": 0, "dy": -0.5, "tilt": 0, "scaleX": 0.99, "scaleY": 1.015, "stretchZ": 1.015, "yaw": 0.13, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": -0.025, "scaleX": 1.02, "scaleY": 0.98, "stretchZ": 0.99, "yaw": 0.16, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "body": [
                {"t": 0, "yaw": -0.08, "twistYaw": -0.18, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.08, "twistYaw": 0.18, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.08, "twistYaw": -0.18, "ease": "easeInOutSine"},
            ],
            "leg_l": [
                {"t": 0.0, "ty": 4.2, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 0.25, "ty": 0.0, "tz": -0.5, "ease": "easeInOutSine"},
                {"t": 0.50, "ty": -3.8, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 0.75, "ty": 0.6, "tz": 3.4, "ease": "easeInOutSine"},
                {"t": 1.0, "ty": 4.2, "tz": 0.2, "ease": "easeInOutSine"},
            ],
            "leg_r": [
                {"t": 0.0, "ty": -3.8, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 0.25, "ty": 0.6, "tz": 3.4, "ease": "easeInOutSine"},
                {"t": 0.50, "ty": 4.2, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 0.75, "ty": 0.0, "tz": -0.5, "ease": "easeInOutSine"},
                {"t": 1.0, "ty": -3.8, "tz": 0.2, "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "tx": -0.4, "ty": -3.8, "tz": 1.0, "ease": "easeInOutSine"},
                {"t": 0.25, "tx": -0.5, "ty": 0.0, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 0.5, "tx": -0.4, "ty": 4.0, "tz": 1.6, "ease": "easeInOutSine"},
                {"t": 0.75, "tx": -0.5, "ty": 0.0, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 1, "tx": -0.4, "ty": -3.8, "tz": 1.0, "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "tx": 0.4, "ty": 4.0, "tz": 1.6, "ease": "easeInOutSine"},
                {"t": 0.25, "tx": 0.5, "ty": 0.0, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 0.5, "tx": 0.4, "ty": -3.8, "tz": 1.0, "ease": "easeInOutSine"},
                {"t": 0.75, "tx": 0.5, "ty": 0.0, "tz": 0.2, "ease": "easeInOutSine"},
                {"t": 1, "tx": 0.4, "ty": 4.0, "tz": 1.6, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0, "pitch": 0.04, "roll": 0.04, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.03, "roll": -0.04, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.04, "roll": 0.04, "frameId": "f0", "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "pitch": 0.0, "roll": -0.04, "ease": "easeInOutSine"},
                {"t": 0.25, "pitch": 0.07, "roll": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": 0.0, "roll": 0.04, "ease": "easeInOutSine"},
                {"t": 0.75, "pitch": 0.07, "roll": 0.0, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.0, "roll": -0.04, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.30, "pitch": -0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.30, "pitch": 0.05, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.30, "pitch": -0.05, "ease": "easeInOutSine"},
            ],
        },
    }

    friendly_wave = {
        "id": "whale-chan:wave",
        "name": "元气招手 · IK Wave",
        "mode": "loop",
        "durationMs": 1600,
        "blendInMs": 160,
        "blendOutMs": 160,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": -0.03, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.14, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "tilt": 0.03, "scaleX": 0.992, "scaleY": 1.01, "stretchZ": 1.012, "yaw": 0.14, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": -0.03, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.14, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "body": [
                {"t": 0, "twistYaw": -0.06, "ease": "easeInOutSine"},
                {"t": 0.5, "twistYaw": 0.06, "ease": "easeInOutSine"},
                {"t": 1, "twistYaw": -0.06, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0, "roll": 0.09, "yaw": -0.06, "pitch": -0.03, "frameId": "f2_happy", "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.05, "yaw": -0.03, "pitch": 0.0, "frameId": "f2_happy", "ease": "easeInOutSine"},
                {"t": 1, "roll": 0.09, "yaw": -0.06, "pitch": -0.03, "frameId": "f2_happy", "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "tx": 2.8, "ty": 2.2, "tz": 13.0, "ease": "easeInOutSine"},
                {"t": 0.25, "tx": 4.8, "ty": 2.4, "tz": 14.2, "ease": "easeInOutSine"},
                {"t": 0.5, "tx": 0.8, "ty": 2.4, "tz": 12.6, "ease": "easeInOutSine"},
                {"t": 0.75, "tx": 4.8, "ty": 2.4, "tz": 14.2, "ease": "easeInOutSine"},
                {"t": 1, "tx": 2.8, "ty": 2.2, "tz": 13.0, "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "tx": -0.6, "ty": 0.2, "tz": 0.4, "ease": "easeInOutSine"},
                {"t": 0.5, "tx": -1.0, "ty": 0.4, "tz": 0.8, "ease": "easeInOutSine"},
                {"t": 1, "tx": -0.6, "ty": 0.2, "tz": 0.4, "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "roll": -0.03, "pitch": 0.02, "ease": "easeInOutSine"},
                {"t": 0.5, "roll": 0.03, "pitch": -0.015, "ease": "easeInOutSine"},
                {"t": 1, "roll": -0.03, "pitch": 0.02, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.28, "pitch": -0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.28, "pitch": 0.05, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.28, "pitch": -0.05, "ease": "easeInOutSine"},
            ],
        },
    }

    happy_hop = {
        "id": "whale-chan:happy-hop",
        "name": "元气欢呼跳 · IK Happy Hop",
        "mode": "loop",
        "durationMs": 1350,
        "blendInMs": 140,
        "blendOutMs": 160,
        "keyframes": [
            {"t": 0, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.16, "ease": "easeOutCubic"},
            {"t": 0.18, "dx": 0, "dy": 0, "tilt": -0.02, "scaleX": 1.08, "scaleY": 0.91, "stretchZ": 0.90, "yaw": 0.14, "ease": "easeOutCubic"},
            {"t": 0.45, "dx": 0, "dy": -5.5, "tilt": 0.03, "scaleX": 0.95, "scaleY": 1.05, "stretchZ": 1.03, "yaw": 0.20, "ease": "easeInOutSine"},
            {"t": 0.72, "dx": 0, "dy": 0, "tilt": -0.02, "scaleX": 1.05, "scaleY": 0.95, "stretchZ": 0.94, "yaw": 0.16, "ease": "easeInOutSine"},
            {"t": 1, "dx": 0, "dy": 0, "tilt": 0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.16, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "head": [
                {"t": 0, "pitch": 0, "roll": 0, "frameId": "f0", "ease": "easeOutCubic"},
                {"t": 0.18, "pitch": 0.08, "roll": -0.03, "frameId": "f0", "ease": "easeOutCubic"},
                {"t": 0.45, "pitch": -0.09, "roll": 0.05, "frameId": "f2_happy", "ease": "easeInOutSine"},
                {"t": 0.72, "pitch": 0.05, "roll": -0.02, "frameId": "f0", "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0, "roll": 0, "frameId": "f0", "ease": "easeInOutSine"},
            ],
            "arm_l": [
                {"t": 0, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeOutCubic"},
                {"t": 0.18, "tx": -0.4, "ty": -1.4, "tz": 0.8, "ease": "easeOutCubic"},
                {"t": 0.45, "tx": -3.0, "ty": 1.6, "tz": 14.8, "ease": "easeInOutSine"},
                {"t": 0.72, "tx": -0.8, "ty": 0.4, "tz": 1.2, "ease": "easeInOutSine"},
                {"t": 1, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
            ],
            "arm_r": [
                {"t": 0, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeOutCubic"},
                {"t": 0.18, "tx": 0.4, "ty": -1.4, "tz": 0.8, "ease": "easeOutCubic"},
                {"t": 0.45, "tx": 3.0, "ty": 1.6, "tz": 14.8, "ease": "easeInOutSine"},
                {"t": 0.72, "tx": 0.8, "ty": 0.4, "tz": 1.2, "ease": "easeInOutSine"},
                {"t": 1, "tx": 0.0, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
            ],
            "leg_l": [
                {"t": 0, "ty": 0.0, "tz": 0.0, "ease": "easeOutCubic"},
                {"t": 0.18, "ty": -0.6, "tz": 2.4, "ease": "easeOutCubic"},
                {"t": 0.45, "ty": -1.4, "tz": 3.4, "ease": "easeInOutSine"},
                {"t": 0.72, "ty": -0.3, "tz": 1.4, "ease": "easeInOutSine"},
                {"t": 1, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
            ],
            "leg_r": [
                {"t": 0, "ty": 0.0, "tz": 0.0, "ease": "easeOutCubic"},
                {"t": 0.18, "ty": -0.6, "tz": 2.4, "ease": "easeOutCubic"},
                {"t": 0.45, "ty": 1.2, "tz": 2.6, "ease": "easeInOutSine"},
                {"t": 0.72, "ty": -0.3, "tz": 1.4, "ease": "easeInOutSine"},
                {"t": 1, "ty": 0.0, "tz": 0.0, "ease": "easeInOutSine"},
            ],
            "hair_back": [
                {"t": 0, "pitch": 0, "ease": "easeInOutSine"},
                {"t": 0.45, "pitch": 0.07, "ease": "easeInOutSine"},
                {"t": 0.72, "pitch": 0.12, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": 0, "pitch": 0, "ease": "easeInOutSine"},
                {"t": 0.45, "yaw": -0.32, "pitch": -0.07, "ease": "easeInOutSine"},
                {"t": 0.72, "yaw": 0.30, "pitch": 0.06, "ease": "easeInOutSine"},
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
            "head": [
                {"t": 0, "frameId": "f0"},
                {"t": 0.85, "frameId": "f1_blink"},
                {"t": 0.91, "frameId": "f0"},
                {"t": 1, "frameId": "f0"},
            ],
            "hair_back": [
                {"t": 0, "pitch": 0.02, "ease": "easeInOutSine"},
                {"t": 0.5, "pitch": -0.02, "ease": "easeInOutSine"},
                {"t": 1, "pitch": 0.02, "ease": "easeInOutSine"},
            ],
            "tail": [
                {"t": 0, "yaw": -0.18, "ease": "easeInOutSine"},
                {"t": 0.5, "yaw": 0.18, "ease": "easeInOutSine"},
                {"t": 1, "yaw": -0.18, "ease": "easeInOutSine"},
            ],
        },
    }

    clips = {
        "idle-breath": idle_breath,
        "walk-bounce": walk_bounce,
        "whale-chan:wave": friendly_wave,
        "whale-chan:happy-hop": happy_hop,
        "turnaround-showcase": turnaround_showcase,
    }

    rig = {
        "id": "whale-chan-ik",
        "name": "Q版深蓝鲸鱼娘 · IK (Whale-chan IK)",
        "parts": parts,
        "clips": clips,
    }

    bundle = {
        "schemaVersion": 1,
        "kind": "voxlet-asset",
        "meta": {
            "id": "whale-chan-ik",
            "name": "Q版深蓝鲸鱼娘 · IK (Whale-chan IK)",
            "version": "1.0.0",
            "author": "Voxlet Studio (voxlet-craft v2 Path 2 modular IK)",
            "license": "CC-BY-NC-SA-4.0",
            "tags": ["anime", "chibi", "maid", "whale-chan", "ik", "two-bone-ik", "twist", "multi-frame"],
            "description": (
                "Path 2 modular Q-chibi DeepSeek Whale-chan built with independent parts, "
                "analytic 2-bone IK limbs, progressive torso twistYaw, and 4 pixel-art facial expression frames."
            ),
            "preview": "assets/characters/whale-chan-ik/preview.png",
        },
        "rig": rig,
        "clips": clips,
        "defaultClipId": "walk-bounce",
    }

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    with open(OUT_DIR / "voxlet.json", "w", encoding="utf-8") as f:
        json.dump(bundle, f, ensure_ascii=False, indent=2)

    # Update assets/registry.json to register whale-chan-ik cleanly alongside whale-chan
    reg_path = ROOT / "assets" / "registry.json"
    registry = json.loads(reg_path.read_text(encoding="utf-8"))
    ik_entry = {
        "id": "whale-chan-ik",
        "name": "Q版深蓝鲸鱼娘 · IK (Whale-chan IK)",
        "kind": "asset",
        "path": "assets/characters/whale-chan-ik/voxlet.json",
        "tags": ["anime", "chibi", "maid", "whale-chan", "ik", "two-bone-ik", "twist"],
        "author": "Voxlet Studio",
        "preview": "assets/characters/whale-chan-ik/preview.png",
        "dimensions": {"width": 26, "depth": 20, "height": 45},
    }
    assets_list = [a for a in registry.get("assets", []) if a.get("id") != "whale-chan-ik"]
    assets_list.append(ik_entry)
    registry["assets"] = assets_list
    registry["updatedAt"] = "2026-12-09"
    with open(reg_path, "w", encoding="utf-8") as f:
        json.dump(registry, f, ensure_ascii=False, indent=2)
        f.write("\n")

    print("Built assets/characters/whale-chan-ik/voxlet.json and updated assets/registry.json.")


if __name__ == "__main__":
    build_rig_and_clips()
