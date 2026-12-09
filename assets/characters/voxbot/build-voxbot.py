#!/usr/bin/env python3
"""
VoxBot — Flagship Hard-Surface 2.5D Sprite-Stacking Showcase Asset for Voxlet.

Sculpts a clean 7-part retro CRT hover-bot (`24x20x26`-scale chassis/head proportions)
with crisp chamfered retro-ivory housing, International Orange accents, recessed glowing
CRT face with 6 expressions (`calm`, `blink`, `happy`, `working_a`, `working_b`, `sleep`),
articulated floating hands, spinning Z-axis radar & hover thruster ring, and 4 zero-artifact
motion clips (`idle`, `working`, `happy`, `sleep`).
"""

from __future__ import annotations

import base64
import json
import math
from pathlib import Path
from typing import Any

import numpy as np

PALETTE: dict[str, tuple[int, int, int, int]] = {
    "shell_top": (248, 245, 236, 255),     # #f8f5ec crisp warm ivory top face
    "shell_main": (233, 227, 211, 255),    # #e9e3d3 warm retro ivory front/primary
    "shell_mid": (208, 200, 178, 255),     # #d0c8b2 warm mid-tone side shading
    "shell_dark": (164, 155, 133, 255),    # #a49b85 lower/rear shadow trim
    "shell_shadow": (112, 106, 92, 255),   # #706a5c deep vent/crease shadow
    "accent_hi": (255, 136, 77, 255),      # #ff884d top accent highlight
    "accent_main": (242, 92, 36, 255),     # #f25c24 International Orange
    "accent_dark": (184, 59, 14, 255),     # #b83b0e deep orange undercut
    "bezel_main": (37, 44, 61, 255),       # #252c3d dark slate bezel/mechanical
    "bezel_deep": (18, 23, 34, 255),       # #121722 CRT deep screen glass
    "metal_hi": (148, 163, 184, 255),      # #94a3b8 brushed aluminum highlight
    "metal_mid": (92, 107, 127, 255),      # #5c6b7f gunmetal collar
    "cyan_bright": (94, 242, 255, 255),    # #5ef2ff emissive CRT cyan
    "cyan_core": (14, 165, 233, 255),      # #0ea5e9 deep plasma cyan
    "amber_glow": (251, 191, 36, 255),     # #fbbf24 amber LED / plasma core
    "pink_blush": (251, 113, 133, 255),    # #fb7185 warm cheek blush
    "mint_ok": (52, 211, 153, 255),        # #34d399 status mint LED
}


def make_vol(w: int, d: int, h: int) -> np.ndarray:
    """Create empty (H, D, W, 4) uint8 RGBA volume (z=0 bottom, y=D-1 front, x=0..W-1 L->R)."""
    return np.zeros((h, d, w, 4), dtype=np.uint8)


def put(vol: np.ndarray, x: int, y: int, z: int, col: str) -> None:
    h, d, w, _ = vol.shape
    if 0 <= x < w and 0 <= y < d and 0 <= z < h:
        vol[z, y, x] = PALETTE[col]


def fill_box(vol: np.ndarray, x0: int, x1: int, y0: int, y1: int, z0: int, z1: int, col: str) -> None:
    h, d, w, _ = vol.shape
    xa, xb = max(0, x0), min(w, x1 + 1)
    ya, yb = max(0, y0), min(d, y1 + 1)
    za, zb = max(0, z0), min(h, z1 + 1)
    if xa < xb and ya < yb and za < zb:
        vol[za:zb, ya:yb, xa:xb] = PALETTE[col]


def clear_box(vol: np.ndarray, x0: int, x1: int, y0: int, y1: int, z0: int, z1: int) -> None:
    h, d, w, _ = vol.shape
    xa, xb = max(0, x0), min(w, x1 + 1)
    ya, yb = max(0, y0), min(d, y1 + 1)
    za, zb = max(0, z0), min(h, z1 + 1)
    if xa < xb and ya < yb and za < zb:
        vol[za:zb, ya:yb, xa:xb] = (0, 0, 0, 0)


def apply_physical_shading(vol: np.ndarray, x0: int, x1: int, y0: int, y1: int, z0: int, z1: int) -> None:
    """Shade exposed top/bottom/side ivory & orange voxels physically without painted black outlines."""
    h, d, w, _ = vol.shape
    top_rgb = np.array(PALETTE["shell_top"][:3], dtype=np.uint8)
    main_rgb = np.array(PALETTE["shell_main"][:3], dtype=np.uint8)
    mid_rgb = np.array(PALETTE["shell_mid"][:3], dtype=np.uint8)
    dark_rgb = np.array(PALETTE["shell_dark"][:3], dtype=np.uint8)
    acc_hi = np.array(PALETTE["accent_hi"][:3], dtype=np.uint8)
    acc_main = np.array(PALETTE["accent_main"][:3], dtype=np.uint8)
    acc_dark = np.array(PALETTE["accent_dark"][:3], dtype=np.uint8)

    orig = vol.copy()
    for z in range(max(0, z0), min(h, z1 + 1)):
        for y in range(max(0, y0), min(d, y1 + 1)):
            for x in range(max(0, x0), min(w, x1 + 1)):
                px = orig[z, y, x]
                if px[3] == 0:
                    continue
                is_shell = np.array_equal(px[:3], main_rgb) or np.array_equal(px[:3], mid_rgb)
                is_acc = np.array_equal(px[:3], acc_main)
                if not is_shell and not is_acc:
                    continue

                top_open = (z + 1 >= h) or (orig[z + 1, y, x, 3] == 0)
                bot_open = (z - 1 < 0) or (orig[z - 1, y, x, 3] == 0)
                back_open = (y - 1 < 0) or (orig[z, y - 1, x, 3] == 0)
                side_open = (x - 1 < 0) or (orig[z, y, x - 1, 3] == 0) or (x + 1 >= w) or (orig[z, y, x + 1, 3] == 0)

                if is_shell:
                    if top_open:
                        vol[z, y, x, :3] = top_rgb
                    elif bot_open:
                        vol[z, y, x, :3] = dark_rgb
                    elif side_open or back_open:
                        vol[z, y, x, :3] = mid_rgb
                elif is_acc:
                    if top_open:
                        vol[z, y, x, :3] = acc_hi
                    elif bot_open:
                        vol[z, y, x, :3] = acc_dark


def encode_rgba_slices(vol: np.ndarray) -> dict[str, Any]:
    h, d, w, _ = vol.shape
    raw = np.ascontiguousarray(vol, dtype=np.uint8).tobytes()
    return {
        "kind": "rgba-slices",
        "dimensions": {"width": int(w), "depth": int(d), "height": int(h)},
        "rgbaBase64": base64.b64encode(raw).decode("ascii"),
    }


def build_thruster_ring() -> np.ndarray:
    """16x16x3 metallic circular hover ring with 4 distinct stabilizer vanes for clear 360 spin."""
    w, d, h = 16, 16, 3
    vol = make_vol(w, d, h)
    cx, cy = 7.5, 7.5
    for z in range(h):
        for y in range(d):
            for x in range(w):
                r = math.hypot(x - cx, y - cy)
                if 3.2 <= r <= 6.2:
                    if z == 2:
                        vol[z, y, x] = PALETTE["metal_hi"] if r >= 4.4 else PALETTE["bezel_main"]
                    elif z == 1:
                        vol[z, y, x] = PALETTE["metal_mid"] if r >= 4.2 else PALETTE["cyan_core"]
                    else:
                        vol[z, y, x] = PALETTE["bezel_main"]
                elif r < 3.2 and z >= 1:
                    vol[z, y, x] = PALETTE["cyan_core"] if r >= 1.8 else PALETTE["bezel_deep"]

    # 4 asymmetric cardinal stabilizer vanes so Z-axis spin reads at 60fps
    # +X / -X International Orange fin blocks
    fill_box(vol, 13, 15, 6, 9, 0, 2, "accent_main")
    fill_box(vol, 13, 15, 6, 9, 2, 2, "accent_hi")
    fill_box(vol, 0, 2, 6, 9, 0, 2, "accent_main")
    fill_box(vol, 0, 2, 6, 9, 2, 2, "accent_hi")
    # +Y / -Y cyan emitter bumpers
    fill_box(vol, 6, 9, 13, 15, 1, 2, "bezel_main")
    fill_box(vol, 7, 8, 14, 15, 1, 2, "cyan_bright")
    fill_box(vol, 6, 9, 0, 2, 1, 2, "bezel_main")
    fill_box(vol, 7, 8, 0, 1, 1, 2, "cyan_bright")
    return vol


def build_thruster_flame_frames() -> dict[str, Any]:
    """10x10x5 plasma exhaust frames: flame_a, flame_b, off."""
    w, d, h = 10, 10, 5
    cx, cy = 4.5, 4.5
    frames: dict[str, Any] = {}

    # flame_a: crisp tall tapered plasma cone
    va = make_vol(w, d, h)
    radii_a = {4: 3.3, 3: 2.8, 2: 2.1, 1: 1.4, 0: 0.9}
    for z, rad in radii_a.items():
        for y in range(d):
            for x in range(w):
                dist = math.hypot(x - cx, y - cy)
                if dist <= rad:
                    if dist <= rad * 0.48 and z >= 1:
                        va[z, y, x] = PALETTE["amber_glow"]
                    else:
                        va[z, y, x] = PALETTE["cyan_bright"] if z >= 2 else PALETTE["cyan_core"]
    frames["flame_a"] = encode_rgba_slices(va)

    # flame_b: wider pulsing burst, shorter tip
    vb = make_vol(w, d, h)
    radii_b = {4: 3.6, 3: 3.1, 2: 2.3, 1: 1.5}
    for z, rad in radii_b.items():
        for y in range(d):
            for x in range(w):
                dist = math.hypot(x - cx, y - cy)
                if dist <= rad:
                    if dist <= rad * 0.52 and z >= 2:
                        vb[z, y, x] = PALETTE["amber_glow"]
                    else:
                        vb[z, y, x] = PALETTE["cyan_core"] if z == 1 else PALETTE["cyan_bright"]
    frames["flame_b"] = encode_rgba_slices(vb)

    # off: quiet standby emitter ring only on top slice
    voff = make_vol(w, d, h)
    for y in range(d):
        for x in range(w):
            dist = math.hypot(x - cx, y - cy)
            if 1.4 <= dist <= 2.7:
                voff[4, y, x] = PALETTE["bezel_main"]
            elif dist < 1.4:
                voff[4, y, x] = PALETTE["cyan_core"]
    frames["off"] = encode_rgba_slices(voff)
    return frames


def build_chassis() -> np.ndarray:
    """20x16x9 chamfered retro-ivory torso with chest console, shoulder sockets & rear battery pack."""
    w, d, h = 20, 16, 9
    vol = make_vol(w, d, h)

    # Core rounded chamfered torso (x=1..18, y=2..14, z=0..8)
    for z in range(h):
        # Taper waist gently at bottom z=0..1 to meet hover ring
        inset = 2 if z == 0 else (1 if z == 1 else 0)
        x0, x1 = 1 + inset, 18 - inset
        y0, y1 = 2 + inset, 14 - inset
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                # 1px corner chamfer in XY
                if (x in (x0, x1)) and (y in (y0, y1)):
                    continue
                vol[z, y, x] = PALETTE["shell_main"]

    # Waist belt dark seam at z=1 and glowing trim at z=2 front corners
    fill_box(vol, 3, 16, 13, 13, 1, 1, "bezel_main")
    fill_box(vol, 3, 16, 2, 2, 1, 1, "bezel_main")

    # Apply physical shell shading before inserting hardware details
    apply_physical_shading(vol, 0, w - 1, 0, d - 1, 0, h - 1)

    # Front chest utility panel (y=13..14, x=5..14, z=2..6)
    fill_box(vol, 5, 14, 14, 14, 2, 6, "shell_shadow")
    fill_box(vol, 6, 13, 14, 14, 3, 5, "bezel_main")
    # Power switch (left orange pill) + status mint LED + horizontal vent louvers
    fill_box(vol, 7, 8, 14, 14, 4, 4, "accent_main")
    put(vol, 10, 14, 4, "mint_ok")
    fill_box(vol, 12, 13, 14, 14, 5, 5, "metal_hi")
    fill_box(vol, 12, 13, 14, 14, 3, 3, "metal_mid")
    # Diagonal retro stripe accent on lower-right chest
    put(vol, 16, 14, 3, "accent_main")
    put(vol, 16, 14, 4, "accent_main")
    put(vol, 15, 14, 2, "accent_main")

    # Shoulder socket ports on left (x=1) and right (x=18)
    for sx, ox in ((1, 0), (18, 19)):
        fill_box(vol, sx, sx, 6, 10, 4, 7, "accent_main")
        fill_box(vol, sx, sx, 7, 9, 5, 6, "bezel_deep")
        fill_box(vol, ox, ox, 7, 9, 5, 6, "metal_mid")

    # Protruding rear retro battery pack (y=0..1, x=5..14, z=2..7)
    fill_box(vol, 5, 14, 0, 1, 2, 7, "bezel_main")
    fill_box(vol, 6, 13, 0, 0, 2, 6, "shell_dark")
    # Orange top carry handle bar
    fill_box(vol, 6, 13, 0, 1, 7, 7, "accent_hi")
    # Glowing vertical charge-level cyan bar on back center
    fill_box(vol, 9, 10, 0, 0, 3, 6, "bezel_deep")
    for cz in range(3, 6):
        put(vol, 9, 0, cz, "cyan_bright")
        put(vol, 10, 0, cz, "cyan_bright")
    put(vol, 9, 0, 6, "mint_ok")
    put(vol, 10, 0, 6, "mint_ok")

    # Top central gunmetal neck turntable collar (z=8, x=6..13, y=5..10)
    fill_box(vol, 6, 13, 5, 10, 8, 8, "metal_mid")
    fill_box(vol, 7, 12, 6, 9, 8, 8, "bezel_main")
    return vol


def build_head_frames() -> dict[str, Any]:
    """24x20x14 chamfered CRT monitor head with ear pods, rear vents, and 6 glowing CRT faces."""
    w, d, h = 24, 20, 14
    base = make_vol(w, d, h)

    # Outer CRT monitor housing (x=2..21, y=3..18, z=0..13) with XY & Z edge chamfers
    for z in range(h):
        z_cham = 1 if (z == 0 or z == h - 1) else 0
        # Back CRT hump narrows toward rear y=0..2 in mid Z
        for y in range(3 + z_cham, 19 - z_cham):
            for x in range(2 + z_cham, 22 - z_cham):
                # Corner chamfer in XY
                if (x in (2 + z_cham, 21 - z_cham)) and (y in (3 + z_cham, 18 - z_cham)):
                    continue
                base[z, y, x] = PALETTE["shell_main"]

    # Rear CRT electron-tube tapered hump (y=1..2, x=5..18, z=2..11)
    fill_box(base, 5, 18, 2, 2, 2, 11, "shell_main")
    fill_box(base, 6, 17, 1, 1, 3, 10, "shell_main")

    # Apply physical shell shading across housing before adding CRT recess & trim
    apply_physical_shading(base, 0, w - 1, 0, d - 1, 0, h - 1)

    # Side ear-pod dials (x=0..1 & x=22..23, y=8..13, z=4..9)
    for x_outer, x_inner in ((0, 1), (23, 22)):
        fill_box(base, x_inner, x_inner, 8, 13, 4, 9, "accent_main")
        clear_box(base, x_inner, x_inner, 8, 8, 4, 4)
        clear_box(base, x_inner, x_inner, 13, 13, 4, 4)
        clear_box(base, x_inner, x_inner, 8, 8, 9, 9)
        clear_box(base, x_inner, x_inner, 13, 13, 9, 9)
        fill_box(base, x_inner, x_inner, 9, 12, 9, 9, "accent_hi")
        fill_box(base, x_outer, x_outer, 9, 12, 5, 8, "metal_hi")
        fill_box(base, x_outer, x_outer, 10, 11, 6, 7, "bezel_main")

    # Top subtle groove framing antenna socket (z=13)
    fill_box(base, 10, 13, 8, 11, 13, 13, "metal_mid")

    # Rear CRT horizontal louver vents + serial orange badge (y=1)
    for vz in (4, 6, 8):
        fill_box(base, 7, 14, 1, 1, vz, vz, "bezel_main")
    fill_box(base, 15, 16, 1, 1, 4, 5, "accent_main")

    # Physically recessed front CRT display cavity:
    # Outer ivory lip sits at y=18..19; carve interior cavity & build bezel frame at y=17..18
    # Add subtle front lip bezel at y=19 around screen perimeter (x=3..20, z=1..12)
    fill_box(base, 3, 20, 19, 19, 1, 12, "shell_main")
    fill_box(base, 3, 20, 19, 19, 12, 12, "shell_top")
    fill_box(base, 3, 20, 19, 19, 1, 1, "shell_dark")
    # Hollow open screen window at y=19 & y=18
    clear_box(base, 4, 19, 19, 19, 2, 11)
    # Dark inner charcoal bezel rim at y=18 (x=3..20, z=2..11)
    fill_box(base, 3, 20, 18, 18, 2, 11, "bezel_main")
    # Deep CRT glass backing at y=16..18 across display aperture (x=4..19, z=3..10 -> 16x8)
    fill_box(base, 4, 19, 16, 18, 3, 10, "bezel_deep")
    # Corner bezel accents
    put(base, 4, 18, 3, "bezel_main")
    put(base, 19, 18, 3, "bezel_main")
    put(base, 4, 18, 10, "bezel_main")
    put(base, 19, 18, 10, "bezel_main")

    def paint_px(vol: np.ndarray, x: int, z: int, col: str) -> None:
        # Paint both y=18 (glass front) and y=17 (backing) so sloped/3-4 angles never bleed dark behind glow
        put(vol, x, 18, z, col)
        put(vol, x, 17, z, col)

    def paint_rect(vol: np.ndarray, x0: int, x1: int, z0: int, z1: int, col: str) -> None:
        for zz in range(z0, z1 + 1):
            for xx in range(x0, x1 + 1):
                paint_px(vol, xx, zz, col)

    frames: dict[str, Any] = {}

    # 1) calm: iconic friendly CRT bot eyes (x=6..8, 15..17, z=6..9) + crisp 4px smile
    v_calm = base.copy()
    paint_rect(v_calm, 6, 8, 6, 9, "cyan_bright")
    paint_rect(v_calm, 15, 17, 6, 9, "cyan_bright")
    paint_rect(v_calm, 10, 13, 4, 4, "cyan_bright")
    paint_px(v_calm, 9, 5, "cyan_core")
    paint_px(v_calm, 14, 5, "cyan_core")
    frames["calm"] = encode_rgba_slices(v_calm)

    # 2) blink: clean horizontal cyber lashes + tiny smile
    v_blink = base.copy()
    paint_rect(v_blink, 6, 8, 7, 7, "cyan_bright")
    paint_rect(v_blink, 15, 17, 7, 7, "cyan_bright")
    paint_rect(v_blink, 10, 13, 4, 4, "cyan_bright")
    frames["blink"] = encode_rgba_slices(v_blink)

    # 3) happy: cheerful ^ ^ eyes + rosy pink blushes + bright U-smile
    v_happy = base.copy()
    for eye_cx in (7, 16):
        paint_px(v_happy, eye_cx - 1, 7, "cyan_bright")
        paint_px(v_happy, eye_cx, 8, "cyan_bright")
        paint_px(v_happy, eye_cx + 1, 7, "cyan_bright")
    paint_rect(v_happy, 5, 6, 5, 5, "pink_blush")
    paint_rect(v_happy, 17, 18, 5, 5, "pink_blush")
    paint_rect(v_happy, 10, 13, 4, 4, "cyan_bright")
    paint_px(v_happy, 9, 5, "cyan_bright")
    paint_px(v_happy, 14, 5, "cyan_bright")
    frames["happy"] = encode_rgba_slices(v_happy)

    # 4) working_a: focused brow eyes + animated mint/amber telemetry terminal bars (phase A)
    v_wa = base.copy()
    paint_rect(v_wa, 6, 8, 8, 9, "cyan_bright")
    paint_rect(v_wa, 15, 17, 8, 9, "cyan_bright")
    paint_rect(v_wa, 6, 11, 5, 5, "mint_ok")
    paint_rect(v_wa, 13, 15, 5, 5, "amber_glow")
    paint_rect(v_wa, 6, 9, 4, 4, "cyan_core")
    paint_rect(v_wa, 11, 17, 4, 4, "mint_ok")
    frames["working_a"] = encode_rgba_slices(v_wa)

    # 5) working_b: focused brow eyes + shifted telemetry bars (phase B)
    v_wb = base.copy()
    paint_rect(v_wb, 6, 8, 8, 9, "cyan_bright")
    paint_rect(v_wb, 15, 17, 8, 9, "cyan_bright")
    paint_rect(v_wb, 6, 8, 5, 5, "amber_glow")
    paint_rect(v_wb, 10, 17, 5, 5, "mint_ok")
    paint_rect(v_wb, 6, 13, 4, 4, "mint_ok")
    paint_rect(v_wb, 15, 17, 4, 4, "cyan_core")
    frames["working_b"] = encode_rgba_slices(v_wb)

    # 6) sleep: quiet warm-amber sleep dashes + single corner standby LED
    v_sleep = base.copy()
    paint_rect(v_sleep, 6, 8, 6, 6, "amber_glow")
    paint_rect(v_sleep, 15, 17, 6, 6, "amber_glow")
    paint_px(v_sleep, 18, 3, "amber_glow")
    frames["sleep"] = encode_rgba_slices(v_sleep)

    return frames


def build_antenna() -> np.ndarray:
    """12x12x6 rotating top radar mast with asymmetric orange dish vane & glowing cyan beacon orb."""
    w, d, h = 12, 12, 6
    vol = make_vol(w, d, h)

    # Central rotating hub + mast (x=5..6, y=5..6)
    fill_box(vol, 4, 7, 4, 7, 0, 1, "metal_mid")
    fill_box(vol, 5, 6, 5, 6, 1, 5, "metal_hi")

    # Horizontal asymmetrical crossbar at z=3..4 (x=1..10, y=5..6)
    fill_box(vol, 1, 10, 5, 6, 3, 3, "metal_mid")
    fill_box(vol, 2, 9, 5, 6, 4, 4, "metal_hi")

    # Left (-X) International Orange directional radar dish (x=0..2, y=3..8, z=2..5)
    fill_box(vol, 1, 2, 3, 8, 2, 5, "accent_main")
    fill_box(vol, 1, 2, 3, 8, 5, 5, "accent_hi")
    fill_box(vol, 0, 0, 4, 7, 3, 4, "accent_dark")

    # Right (+X) glowing dual-tone beacon orb (x=9..11, y=4..7, z=2..5)
    fill_box(vol, 9, 11, 4, 7, 2, 4, "bezel_main")
    fill_box(vol, 10, 11, 5, 6, 3, 5, "cyan_bright")
    put(vol, 10, 5, 5, "amber_glow")
    put(vol, 10, 6, 5, "amber_glow")
    return vol


def build_hand() -> np.ndarray:
    """6x8x6 floating sculpted articulated sci-fi hand/mitten with wrist cuff & glowing palm dot."""
    w, d, h = 6, 8, 6
    vol = make_vol(w, d, h)

    # Outer retro ivory glove shell (x=0..5, y=1..7, z=1..5)
    for z in range(1, 6):
        inset_x = 1 if z in (1, 5) else 0
        for y in range(2, 8):
            for x in range(inset_x, 6 - inset_x):
                if (x in (inset_x, 5 - inset_x)) and y == 7:
                    continue
                vol[z, y, x] = PALETTE["shell_main"]

    # Dark articulated inner palm / finger underside (z=0..1, y=3..7)
    fill_box(vol, 1, 4, 3, 6, 0, 0, "bezel_main")
    fill_box(vol, 2, 3, 4, 5, 0, 0, "cyan_bright")
    fill_box(vol, 1, 4, 7, 7, 1, 2, "bezel_main")

    # Apply physical shell shading
    apply_physical_shading(vol, 0, w - 1, 0, d - 1, 0, h - 1)

    # International Orange wrist cuff ring at back (y=0..1)
    fill_box(vol, 1, 4, 0, 1, 1, 4, "accent_main")
    fill_box(vol, 1, 4, 0, 1, 4, 4, "accent_hi")
    fill_box(vol, 2, 3, 0, 0, 2, 3, "metal_hi")
    return vol


def quarter_spin_track(turns: int = 1, z_fn: Any = None, extra_fn: Any = None) -> list[dict[str, Any]]:
    """Build smooth continuous Z-axis spin keyframes using 90-degree quarter steps (linear interpolation)."""
    angles = [0.0, math.pi * 0.5, math.pi, -math.pi * 0.5]
    total_steps = 4 * turns
    kfs: list[dict[str, Any]] = []
    for i in range(total_steps + 1):
        t = i / total_steps
        yaw = angles[i % 4]
        kf: dict[str, Any] = {
            "t": round(t, 6),
            "x": 0,
            "y": 0,
            "z": round(float(z_fn(t)), 4) if z_fn else 0,
            "yaw": round(yaw, 6),
            "ease": "linear",
        }
        if extra_fn:
            kf.update(extra_fn(t))
        kfs.append(kf)
    return kfs


def build_clips() -> dict[str, Any]:
    # --- 1) IDLE: calm hover bob + radar/ring spin + natural blink + counter-bobbing hands ---
    flame_idle = []
    for i in range(9):
        t = i / 8.0
        flame_idle.append({
            "t": round(t, 6),
            "frameId": "flame_a" if i % 2 == 0 else "flame_b",
            "ease": "linear",
        })

    idle_clip = {
        "id": "idle",
        "name": "Idle Hover",
        "mode": "loop",
        "durationMs": 2400,
        "blendInMs": 140,
        "blendOutMs": 140,
        "keyframes": [
            {"t": 0.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "z": 1.3, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 1.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1, "yaw": 0.0, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "thruster_ring": quarter_spin_track(1, z_fn=lambda t: -0.25 * math.sin(2 * math.pi * t)),
            "thruster_flame": flame_idle,
            "chassis": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0, "y": 0, "z": 0.35, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "frameId": "calm", "ease": "easeInOutSine"},
                {"t": 0.25, "x": 0, "y": 0, "z": 0.25, "yaw": 0.16, "frameId": "calm", "ease": "easeInOutSine"},
                {"t": 0.48, "x": 0, "y": 0, "z": 0.3, "yaw": 0.02, "frameId": "blink", "ease": "easeInOutSine"},
                {"t": 0.56, "x": 0, "y": 0, "z": 0.28, "yaw": -0.02, "frameId": "calm", "ease": "easeInOutSine"},
                {"t": 0.78, "x": 0, "y": 0, "z": 0.2, "yaw": -0.16, "frameId": "calm", "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "frameId": "calm", "ease": "easeInOutSine"},
            ],
            "antenna": quarter_spin_track(1),
            "hand_l": [
                {"t": 0.0, "x": 0.0, "y": 0.0, "z": -0.6, "yaw": 0.08, "ease": "easeInOutSine"},
                {"t": 0.5, "x": -0.5, "y": 0.8, "z": 1.4, "yaw": -0.08, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0.0, "y": 0.0, "z": -0.6, "yaw": 0.08, "ease": "easeInOutSine"},
            ],
            "hand_r": [
                {"t": 0.0, "x": 0.0, "y": 0.0, "z": 1.0, "yaw": -0.08, "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0.5, "y": -0.6, "z": -0.9, "yaw": 0.08, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0.0, "y": 0.0, "z": 1.0, "yaw": -0.08, "ease": "easeInOutSine"},
            ],
        },
    }

    # --- 2) WORKING: hands brought forward alternating crisp keyboard/console taps + scrolling CRT bars ---
    flame_work = [{"t": round(i / 8.0, 6), "frameId": "flame_a" if i % 2 == 0 else "flame_b", "ease": "linear"} for i in range(9)]
    head_work = []
    for i in range(9):
        t = i / 8.0
        yaw = 0.14 * math.sin(2.0 * math.pi * t)
        head_work.append({
            "t": round(t, 6),
            "x": 0,
            "y": 0,
            "z": 0.0,
            "yaw": round(yaw, 4),
            "frameId": "working_a" if i % 2 == 0 else "working_b",
            "ease": "easeInOutSine",
        })
    head_work[-1]["yaw"] = 0.0
    head_work[-1]["frameId"] = "working_a"

    hand_l_work = []
    hand_r_work = []
    for i in range(9):
        t = i / 8.0
        # 4 crisp alternating typing taps per 1600ms cycle
        lz = 2.8 if i % 2 == 0 else -0.8
        rz = -0.8 if i % 2 == 0 else 2.8
        hand_l_work.append({"t": round(t, 6), "x": 6.5, "y": 9.0, "z": lz, "yaw": 0.36, "ease": "easeInOutSine"})
        hand_r_work.append({"t": round(t, 6), "x": -6.5, "y": 9.0, "z": rz, "yaw": -0.36, "ease": "easeInOutSine"})

    working_clip = {
        "id": "working",
        "name": "Working / Typing",
        "mode": "loop",
        "durationMs": 1600,
        "blendInMs": 120,
        "blendOutMs": 120,
        "keyframes": [
            {"t": 0.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "z": 0.55, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 1.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1, "yaw": 0.0, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "thruster_ring": quarter_spin_track(2),
            "thruster_flame": flame_work,
            "chassis": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0, "y": 0, "z": 0.2, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "head": head_work,
            "antenna": quarter_spin_track(2),
            "hand_l": hand_l_work,
            "hand_r": hand_r_work,
        },
    }

    # --- 3) HAPPY: celebratory full 360 spin + bouncy hover + hands raised high cheering + ^ ^ rosy face ---
    happy_clip = {
        "id": "happy",
        "name": "Happy Cheer Spin",
        "mode": "loop",
        "durationMs": 1400,
        "blendInMs": 120,
        "blendOutMs": 120,
        "spinYawTurns": 1,
        "keyframes": [
            {"t": 0.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.96, "yaw": 0.0, "ease": "easeOutCubic"},
            {"t": 0.25, "dx": 0, "dy": 0, "z": 3.8, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.04, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.96, "yaw": 0.0, "ease": "easeOutCubic"},
            {"t": 0.75, "dx": 0, "dy": 0, "z": 3.8, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.04, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 1.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.96, "yaw": 0.0, "ease": "easeOutCubic"},
        ],
        "partTracks": {
            "thruster_ring": quarter_spin_track(2),
            "thruster_flame": [{"t": round(i / 8.0, 6), "frameId": "flame_a" if i % 2 == 0 else "flame_b", "ease": "linear"} for i in range(9)],
            "chassis": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0, "y": 0, "z": 0.4, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "frameId": "happy", "ease": "easeInOutSine"},
                {"t": 0.25, "x": 0, "y": 0, "z": 0.6, "yaw": 0.10, "frameId": "happy", "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "frameId": "happy", "ease": "easeInOutSine"},
                {"t": 0.75, "x": 0, "y": 0, "z": 0.6, "yaw": -0.10, "frameId": "happy", "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "frameId": "happy", "ease": "easeInOutSine"},
            ],
            "antenna": quarter_spin_track(2),
            "hand_l": [
                {"t": 0.0, "x": -1.8, "y": 1.5, "z": 13.5, "yaw": -0.2, "ease": "easeInOutSine"},
                {"t": 0.25, "x": -2.2, "y": 2.0, "z": 16.5, "yaw": 0.15, "ease": "easeInOutSine"},
                {"t": 0.5, "x": -1.8, "y": 1.5, "z": 13.5, "yaw": -0.2, "ease": "easeInOutSine"},
                {"t": 0.75, "x": -2.2, "y": 2.0, "z": 16.5, "yaw": 0.15, "ease": "easeInOutSine"},
                {"t": 1.0, "x": -1.8, "y": 1.5, "z": 13.5, "yaw": -0.2, "ease": "easeInOutSine"},
            ],
            "hand_r": [
                {"t": 0.0, "x": 1.8, "y": 1.5, "z": 13.5, "yaw": 0.2, "ease": "easeInOutSine"},
                {"t": 0.25, "x": 2.2, "y": 2.0, "z": 16.5, "yaw": -0.15, "ease": "easeInOutSine"},
                {"t": 0.5, "x": 1.8, "y": 1.5, "z": 13.5, "yaw": 0.2, "ease": "easeInOutSine"},
                {"t": 0.75, "x": 2.2, "y": 2.0, "z": 16.5, "yaw": -0.15, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 1.8, "y": 1.5, "z": 13.5, "yaw": 0.2, "ease": "easeInOutSine"},
            ],
        },
    }

    # --- 4) SLEEP: lowered grounded rest + powered-down thruster + dimmed amber CRT ---
    sleep_clip = {
        "id": "sleep",
        "name": "Sleep Standby",
        "mode": "loop",
        "durationMs": 3200,
        "blendInMs": 200,
        "blendOutMs": 200,
        "keyframes": [
            {"t": 0.0, "dx": 0, "dy": 0, "z": -2.4, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.98, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 0.5, "dx": 0, "dy": 0, "z": -2.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.0, "yaw": 0.0, "ease": "easeInOutSine"},
            {"t": 1.0, "dx": 0, "dy": 0, "z": -2.4, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.98, "yaw": 0.0, "ease": "easeInOutSine"},
        ],
        "partTracks": {
            "thruster_ring": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "thruster_flame": [
                {"t": 0.0, "frameId": "off", "ease": "linear"},
                {"t": 1.0, "frameId": "off", "ease": "linear"},
            ],
            "chassis": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0, "y": 0, "z": 0.2, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "head": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "frameId": "sleep", "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0, "y": 0, "z": 0.3, "yaw": 0.0, "frameId": "sleep", "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "frameId": "sleep", "ease": "easeInOutSine"},
            ],
            "antenna": [
                {"t": 0.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0, "y": 0, "z": 0.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "hand_l": [
                {"t": 0.0, "x": 0.5, "y": -0.8, "z": -1.2, "yaw": 0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "x": 0.5, "y": -0.8, "z": -0.8, "yaw": 0.05, "ease": "easeInOutSine"},
                {"t": 1.0, "x": 0.5, "y": -0.8, "z": -1.2, "yaw": 0.05, "ease": "easeInOutSine"},
            ],
            "hand_r": [
                {"t": 0.0, "x": -0.5, "y": -0.8, "z": -1.2, "yaw": -0.05, "ease": "easeInOutSine"},
                {"t": 0.5, "x": -0.5, "y": -0.8, "z": -0.8, "yaw": -0.05, "ease": "easeInOutSine"},
                {"t": 1.0, "x": -0.5, "y": -0.8, "z": -1.2, "yaw": -0.05, "ease": "easeInOutSine"},
            ],
        },
    }

    return {
        "idle": idle_clip,
        "working": working_clip,
        "happy": happy_clip,
        "sleep": sleep_clip,
    }


def main() -> None:
    ring_vol = build_thruster_ring()
    flame_frames = build_thruster_flame_frames()
    chassis_vol = build_chassis()
    head_frames = build_head_frames()
    antenna_vol = build_antenna()
    hand_l_vol = build_hand()
    hand_r_vol = hand_l_vol[:, :, ::-1, :].copy()  # exact X-mirror for right hand

    clips = build_clips()

    bundle = {
        "schemaVersion": 1,
        "kind": "voxlet-asset",
        "meta": {
            "id": "voxbot",
            "name": "VoxBot (Retro CRT Hover-Bot)",
            "author": "Voxlet",
            "version": "1.0.0",
            "tags": ["hard-surface", "robot", "crt", "mascot", "sprite-stack"],
            "license": "CC-BY-4.0",
        },
        "rig": {
            "id": "voxbot",
            "name": "VoxBot (Retro CRT Hover-Bot)",
            "parts": [
                {
                    "id": "thruster_ring",
                    "offset": {"x": 0, "y": 0, "z": 4},
                    "model": {
                        "id": "voxbot-thruster-ring",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                        "source": encode_rgba_slices(ring_vol),
                    },
                },
                {
                    "id": "thruster_flame",
                    "parentId": "thruster_ring",
                    "offset": {"x": 0, "y": 0, "z": -4},
                    "model": {
                        "id": "voxbot-thruster-flame",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                        "defaultFrameId": "flame_a",
                        "frames": flame_frames,
                    },
                },
                {
                    "id": "chassis",
                    "offset": {"x": 0, "y": 0, "z": 7},
                    "model": {
                        "id": "voxbot-chassis",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                        "source": encode_rgba_slices(chassis_vol),
                    },
                },
                {
                    "id": "head",
                    "parentId": "chassis",
                    "offset": {"x": 0, "y": 0, "z": 8},
                    "model": {
                        "id": "voxbot-head",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                        "defaultFrameId": "calm",
                        "frames": head_frames,
                    },
                },
                {
                    "id": "antenna",
                    "parentId": "head",
                    "offset": {"x": 0, "y": 0, "z": 13},
                    "model": {
                        "id": "voxbot-antenna",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                        "source": encode_rgba_slices(antenna_vol),
                    },
                },
                {
                    "id": "hand_l",
                    "parentId": "chassis",
                    "offset": {"x": -14, "y": 3, "z": 2},
                    "model": {
                        "id": "voxbot-hand-l",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.5},
                        "source": encode_rgba_slices(hand_l_vol),
                    },
                },
                {
                    "id": "hand_r",
                    "parentId": "chassis",
                    "offset": {"x": 14, "y": 3, "z": 2},
                    "model": {
                        "id": "voxbot-hand-r",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.5},
                        "source": encode_rgba_slices(hand_r_vol),
                    },
                },
            ],
            "clips": clips,
            "stateMap": {
                "rest": "idle",
                "idle": "idle",
                "working": "working",
                "happy": "happy",
                "sleep": "sleep",
            },
            "supportsExpression": True,
        },
        "clips": clips,
        "defaultClipId": "idle",
    }

    out_path = Path(__file__).resolve().parent / "voxbot.voxlet.json"
    out_path.write_text(json.dumps(bundle, indent=2), encoding="utf-8")

    total_voxels = (
        int((ring_vol[:, :, :, 3] > 0).sum())
        + int((chassis_vol[:, :, :, 3] > 0).sum())
        + int((antenna_vol[:, :, :, 3] > 0).sum())
        + int((hand_l_vol[:, :, :, 3] > 0).sum()) * 2
    )
    print(json.dumps({
        "ok": True,
        "parts": 7,
        "clips": list(clips.keys()),
        "headFrames": list(head_frames.keys()),
        "flameFrames": list(flame_frames.keys()),
        "nonHeadVoxels": total_voxels,
        "outPath": str(out_path),
    }, indent=2))


if __name__ == "__main__":
    main()
