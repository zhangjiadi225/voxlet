"""Particle editor AI planner with offline Chinese rules and optional remote LLM."""

from __future__ import annotations

import copy
import ipaddress
import json
import math
import os
import re
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

# Validation bounds matching crates/voxlet-sim/src/particle_rig/editing/types.rs
RADIUS_MIN = 12.0
RADIUS_MAX = 400.0
DEFAULT_RADIUS = 90.0
SCALE_MIN = 0.75
SCALE_MAX = 1.25
ANGLE_MIN = -30.0
ANGLE_MAX = 30.0
HZ_MIN = 0.05
HZ_MAX = 4.0
PHASE_MIN = -360.0
PHASE_MAX = 360.0
DISPLACEMENT_RATIO = 0.35
DISPLACEMENT_EPS = 1e-4
DEFAULT_FUZZY_SCALE_PCT = 10.0
DEFAULT_FUZZY_MOVE_PX = 6.0
DEFAULT_FUZZY_ANGLE_DEG = 8.0

VALID_SCOPES = frozenset({"point", "brush", "part"})
VALID_WAVES = frozenset({"sine", "orbit"})
VALID_LAYER_KEYS = frozenset({"key", "radius", "color", "shape", "motion"})
VALID_COLOR_KEYS = frozenset({"rgb", "scope", "mix", "tint"})
VALID_SHAPE_KEYS = frozenset({"offset", "scale", "angle"})
VALID_MOTION_KEYS = frozenset({"amplitude", "hz", "phase", "kind", "channel"})

MAX_TEXT_LEN = 500
MAX_SUMMARY_LEN = 200
MAX_CHANNEL_LEN = 64
MAX_RESPONSE_BYTES = 65536
HTTP_TIMEOUT_SECS = 15.0

# Common Chinese color names mapped to RGB triples (longest keys matched first).
COLOR_MAP: dict[str, list[int]] = {
    "珊瑚红": [255, 111, 97],
    "薰衣草紫": [181, 126, 220],
    "薄荷绿": [102, 217, 173],
    "樱花粉": [255, 183, 197],
    "柠檬黄": [255, 232, 82],
    "奶油白": [255, 248, 231],
    "玫瑰红": [227, 38, 82],
    "宝石蓝": [15, 82, 186],
    "翡翠绿": [46, 204, 113],
    "琥珀色": [255, 191, 0],
    "桃红色": [244, 114, 148],
    "玫红色": [233, 30, 99],
    "天蓝色": [92, 184, 255],
    "浅蓝色": [135, 206, 250],
    "深蓝色": [32, 74, 156],
    "靛蓝色": [75, 0, 130],
    "浅绿色": [134, 226, 158],
    "深绿色": [28, 122, 68],
    "墨绿色": [24, 92, 64],
    "草绿色": [124, 198, 72],
    "浅紫色": [190, 144, 232],
    "深紫色": [102, 45, 145],
    "粉红色": [255, 148, 184],
    "橘红色": [255, 99, 71],
    "橙红色": [255, 87, 51],
    "金黄色": [255, 204, 51],
    "暖白色": [255, 245, 230],
    "桃红": [244, 114, 148],
    "玫红": [233, 30, 99],
    "天蓝": [92, 184, 255],
    "浅蓝": [135, 206, 250],
    "深蓝": [32, 74, 156],
    "靛蓝": [75, 0, 130],
    "浅绿": [134, 226, 158],
    "深绿": [28, 122, 68],
    "墨绿": [24, 92, 64],
    "草绿": [124, 198, 72],
    "浅紫": [190, 144, 232],
    "深紫": [102, 45, 145],
    "粉红": [255, 148, 184],
    "橘红": [255, 99, 71],
    "橙红": [255, 87, 51],
    "金黄": [255, 204, 51],
    "暖白": [255, 245, 230],
    "珊瑚": [255, 111, 97],
    "红色": [235, 64, 52],
    "绿色": [64, 192, 108],
    "蓝色": [59, 130, 246],
    "紫色": [155, 89, 182],
    "黄色": [250, 204, 21],
    "橙色": [249, 115, 22],
    "橘色": [249, 115, 22],
    "粉色": [244, 114, 182],
    "青色": [34, 211, 238],
    "金色": [245, 190, 48],
    "棕色": [146, 86, 52],
    "褐色": [128, 74, 48],
    "灰色": [148, 163, 184],
    "白色": [248, 250, 252],
    "黑色": [24, 28, 36],
    "红": [235, 64, 52],
    "绿": [64, 192, 108],
    "蓝": [59, 130, 246],
    "紫": [155, 89, 182],
    "黄": [250, 204, 21],
    "橙": [249, 115, 22],
    "橘": [249, 115, 22],
    "粉": [244, 114, 182],
    "青": [34, 211, 238],
    "金": [245, 190, 48],
    "棕": [146, 86, 52],
    "灰": [148, 163, 184],
    "白": [248, 250, 252],
    "黑": [24, 28, 36],
}
_SORTED_COLOR_NAMES = sorted(COLOR_MAP.keys(), key=len, reverse=True)

_HEX_COLOR_RE = re.compile(r"#([0-9a-fA-F]{6})\b")
_NUMBER_RE = r"([+-]?\d+(?:\.\d+)?)"


def _is_number(val: Any) -> bool:
    return isinstance(val, (int, float)) and not isinstance(val, bool) and math.isfinite(float(val))


def _is_int(val: Any) -> bool:
    return isinstance(val, int) and not isinstance(val, bool)


def _clamp(val: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, val))


def _round2(val: float) -> float:
    return round(float(val), 4)


def _validate_key(raw: Any) -> dict[str, Any]:
    if not isinstance(raw, dict):
        raise ValueError("缺少有效的粒子标识 key")
    asset = raw.get("asset")
    element = raw.get("element")
    if not isinstance(asset, str) or not asset.strip():
        raise ValueError("粒子 key.asset 无效")
    if not isinstance(element, dict) or element.get("kind") != "pixel":
        raise ValueError("仅支持 pixel 类型的粒子 key")
    x = element.get("x")
    y = element.get("y")
    if not _is_int(x) or not _is_int(y) or x < 0 or y < 0:
        raise ValueError("粒子 key 坐标无效")
    return {
        "asset": asset,
        "element": {"kind": "pixel", "x": x, "y": y},
    }


def _validate_color(raw: Any) -> dict[str, Any] | None:
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ValueError("color 必须是对象或 null")
    unknown = set(raw.keys()) - VALID_COLOR_KEYS
    if unknown:
        raise ValueError(f"color 包含未知字段: {sorted(unknown)}")
    rgb = raw.get("rgb")
    if not isinstance(rgb, list) or len(rgb) != 3 or not all(_is_int(c) and 0 <= c <= 255 for c in rgb):
        raise ValueError("color.rgb 必须是三个 0..255 的整数")
    scope = raw.get("scope")
    if scope not in VALID_SCOPES:
        raise ValueError("color.scope 必须是 point、brush 或 part")
    mix = raw.get("mix", 1.0)
    if not _is_number(mix) or not (0.0 <= float(mix) <= 1.0):
        raise ValueError("color.mix 必须在 [0, 1] 范围内")
    tint = raw.get("tint", False)
    if not isinstance(tint, bool):
        raise ValueError("color.tint 必须是布尔值")
    return {
        "rgb": [int(rgb[0]), int(rgb[1]), int(rgb[2])],
        "scope": scope,
        "mix": _round2(float(mix)),
        "tint": tint,
    }


def _validate_shape(raw: Any) -> dict[str, Any] | None:
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ValueError("shape 必须是对象或 null")
    unknown = set(raw.keys()) - VALID_SHAPE_KEYS
    if unknown:
        raise ValueError(f"shape 包含未知字段: {sorted(unknown)}")
    offset = raw.get("offset", [0.0, 0.0])
    if not isinstance(offset, list) or len(offset) != 2 or not all(_is_number(v) for v in offset):
        raise ValueError("shape.offset 必须是长度为 2 的有限数值数组")
    scale = raw.get("scale", [1.0, 1.0])
    if (
        not isinstance(scale, list)
        or len(scale) != 2
        or not all(_is_number(v) and SCALE_MIN <= float(v) <= SCALE_MAX for v in scale)
    ):
        raise ValueError(f"shape.scale 必须在 [{SCALE_MIN}, {SCALE_MAX}] 范围内")
    angle = raw.get("angle", 0.0)
    if not _is_number(angle) or not (ANGLE_MIN <= float(angle) <= ANGLE_MAX):
        raise ValueError(f"shape.angle 必须在 [{ANGLE_MIN}, {ANGLE_MAX}] 范围内")
    return {
        "offset": [_round2(float(offset[0])), _round2(float(offset[1]))],
        "scale": [_round2(float(scale[0])), _round2(float(scale[1]))],
        "angle": _round2(float(angle)),
    }


def _validate_motion(raw: Any) -> dict[str, Any] | None:
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ValueError("motion 必须是对象或 null")
    unknown = set(raw.keys()) - VALID_MOTION_KEYS
    if unknown:
        raise ValueError(f"motion 包含未知字段: {sorted(unknown)}")
    amplitude = raw.get("amplitude")
    if not isinstance(amplitude, list) or len(amplitude) != 2 or not all(_is_number(v) for v in amplitude):
        raise ValueError("motion.amplitude 必须是长度为 2 的有限数值数组")
    hz = raw.get("hz")
    if not _is_number(hz) or not (HZ_MIN <= float(hz) <= HZ_MAX):
        raise ValueError(f"motion.hz 必须在 [{HZ_MIN}, {HZ_MAX}] 范围内")
    phase = raw.get("phase", 0.0)
    if not _is_number(phase) or not (PHASE_MIN <= float(phase) <= PHASE_MAX):
        raise ValueError(f"motion.phase 必须在 [{PHASE_MIN}, {PHASE_MAX}] 范围内")
    kind = raw.get("kind", "sine")
    if kind not in VALID_WAVES:
        raise ValueError("motion.kind 必须是 sine 或 orbit")
    channel = raw.get("channel", None)
    if channel is not None:
        if not isinstance(channel, str) or not channel.strip() or len(channel) > MAX_CHANNEL_LEN:
            raise ValueError("motion.channel 无效")
        channel = channel.strip()
    return {
        "amplitude": [_round2(float(amplitude[0])), _round2(float(amplitude[1]))],
        "hz": _round2(float(hz)),
        "phase": _round2(float(phase)),
        "kind": kind,
        "channel": channel,
    }


def _validate_layer(raw: Any, bound_key: dict[str, Any], allow_empty: bool = False) -> dict[str, Any]:
    if not isinstance(raw, dict):
        raise ValueError("layer 必须是对象")
    unknown = set(raw.keys()) - VALID_LAYER_KEYS
    if unknown:
        raise ValueError(f"layer 包含未知字段: {sorted(unknown)}")
    radius = raw.get("radius", DEFAULT_RADIUS)
    if not _is_number(radius) or not (RADIUS_MIN <= float(radius) <= RADIUS_MAX):
        raise ValueError(f"layer.radius 必须在 [{RADIUS_MIN}, {RADIUS_MAX}] 范围内")
    radius_f = _round2(float(radius))
    color = _validate_color(raw.get("color"))
    shape = _validate_shape(raw.get("shape"))
    motion = _validate_motion(raw.get("motion"))

    if not allow_empty and color is None and shape is None and motion is None:
        raise ValueError("图层不能为空，至少需要颜色、形变或运动之一")

    max_disp = radius_f * DISPLACEMENT_RATIO
    for axis in (0, 1):
        off = abs(shape["offset"][axis]) if shape is not None else 0.0
        amp = abs(motion["amplitude"][axis]) if motion is not None else 0.0
        if off + amp > max_disp + 1e-6:
            raise ValueError(
                f"位移与振幅之和 ({off + amp:.2f}) 超过半径限制 ({max_disp:.2f})"
            )

    return {
        "key": copy.deepcopy(bound_key),
        "radius": radius_f,
        "color": color,
        "shape": shape,
        "motion": motion,
    }


def _fit_displacement_budget(layer: dict[str, Any]) -> None:
    """Ensure offset + amplitude stays within radius * 0.35 on both axes."""
    shape = layer.get("shape")
    motion = layer.get("motion")
    if shape is None and motion is None:
        return

    needed_radius = float(layer["radius"])
    for axis in (0, 1):
        off = abs(shape["offset"][axis]) if shape is not None else 0.0
        amp = abs(motion["amplitude"][axis]) if motion is not None else 0.0
        if off + amp > needed_radius * DISPLACEMENT_RATIO:
            needed_radius = max(needed_radius, (off + amp) / DISPLACEMENT_RATIO + 1.0)

    layer["radius"] = _round2(_clamp(needed_radius, RADIUS_MIN, RADIUS_MAX))
    max_disp = layer["radius"] * DISPLACEMENT_RATIO - DISPLACEMENT_EPS

    for axis in (0, 1):
        off = shape["offset"][axis] if shape is not None else 0.0
        amp = motion["amplitude"][axis] if motion is not None else 0.0
        total = abs(off) + abs(amp)
        if total > max_disp and total > 0.0:
            ratio = max_disp / total
            if shape is not None:
                shape["offset"][axis] = _round2(off * ratio)
            if motion is not None:
                motion["amplitude"][axis] = _round2(amp * ratio)


def _detect_scope(text: str) -> str | None:
    if any(k in text for k in ("只把这个粒子", "只改这个粒子", "这个粒子", "单个粒子", "单点", "只改这个点", "这个点")):
        return "point"
    if any(k in text for k in ("画笔", "笔刷", "局部", "周围", "附近")):
        return "brush"
    if any(k in text for k in ("整个部件", "整块部件", "全部部件", "部件", "整体", "整个")):
        return "part"
    return None


def _detect_color(text: str) -> tuple[str, list[int]] | None:
    hex_match = _HEX_COLOR_RE.search(text)
    if hex_match:
        h = hex_match.group(1)
        return f"#{h.upper()}", [int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)]
    for name in _SORTED_COLOR_NAMES:
        if name in text:
            return name, list(COLOR_MAP[name])
    return None


def _plan_offline(text: str, base_layer: dict[str, Any], bound_key: dict[str, Any]) -> dict[str, Any]:
    layer = copy.deepcopy(base_layer)
    actions: list[str] = []

    # 1. Explicit radius adjustment
    radius_match = re.search(rf"(?:半径|影响范围|范围)\s*(?:调成|改为|设为|为|到)?\s*{_NUMBER_RE}", text)
    if radius_match:
        new_r = _clamp(float(radius_match.group(1)), RADIUS_MIN, RADIUS_MAX)
        layer["radius"] = _round2(new_r)
        actions.append(f"半径 {layer['radius']:g}px")

    # 2. Color edits
    detected_scope = _detect_scope(text)
    detected_color = _detect_color(text)
    if detected_color is not None:
        color_name, rgb = detected_color
        prev_color = layer.get("color")
        scope = detected_scope or (prev_color["scope"] if isinstance(prev_color, dict) else "part")
        mix = float(prev_color["mix"]) if isinstance(prev_color, dict) else 1.0

        mix_match = re.search(rf"(?:混合|浓度|强度|不透明度)\s*{_NUMBER_RE}\s*(%)?", text)
        if mix_match:
            raw_mix = float(mix_match.group(1))
            if mix_match.group(2) == "%" or raw_mix > 1.0:
                raw_mix /= 100.0
            mix = _clamp(raw_mix, 0.0, 1.0)

        if any(k in text for k in ("纯色", "覆盖", "不保留阴影")):
            tint = False
        elif any(k in text for k in ("保留阴影", "染色", "染成", "着色")):
            tint = scope != "point"
        elif detected_scope is not None:
            tint = scope != "point"
        elif isinstance(prev_color, dict):
            tint = bool(prev_color.get("tint", scope != "point"))
        else:
            tint = scope != "point"

        layer["color"] = {
            "rgb": rgb,
            "scope": scope,
            "mix": _round2(mix),
            "tint": tint,
        }
        scope_label = {"point": "单点", "brush": "画笔", "part": "部件"}[scope]
        actions.append(f"{scope_label}改色为{color_name}")

    # 3. Shape edits (offset, scale, angle)
    shape_changed = False
    shape = copy.deepcopy(layer["shape"]) if isinstance(layer.get("shape"), dict) else {
        "offset": [0.0, 0.0],
        "scale": [1.0, 1.0],
        "angle": 0.0,
    }

    if any(k in text for k in ("重置形变", "取消形变", "恢复形状", "停止形变")):
        layer["shape"] = None
        actions.append("重置形变")
    else:
        move_patterns = [
            (
                rf"(?:向右(?:移动|微移|移)|往右(?:移动|微移|移)|右微移|右移)\s*{_NUMBER_RE}\s*(?:像素|px)?",
                r"(?:稍微|略微|微微|轻轻|稍)?(?:向右(?:移动|微移|移)|往右(?:移动|微移|移)|右微移|右移)(?:一点儿?|一些|些许|些)?",
                0,
                1.0,
                "右移",
            ),
            (
                rf"(?:向左(?:移动|微移|移)|往左(?:移动|微移|移)|左微移|左移)\s*{_NUMBER_RE}\s*(?:像素|px)?",
                r"(?:稍微|略微|微微|轻轻|稍)?(?:向左(?:移动|微移|移)|往左(?:移动|微移|移)|左微移|左移)(?:一点儿?|一些|些许|些)?",
                0,
                -1.0,
                "左移",
            ),
            (
                rf"(?:向下(?:移动|微移|移)|往下(?:移动|微移|移)|下微移|下移)\s*{_NUMBER_RE}\s*(?:像素|px)?",
                r"(?:稍微|略微|微微|轻轻|稍)?(?:向下(?:移动|微移|移)|往下(?:移动|微移|移)|下微移|下移)(?:一点儿?|一些|些许|些)?",
                1,
                1.0,
                "下移",
            ),
            (
                rf"(?:向上(?:移动|微移|移)|往上(?:移动|微移|移)|上微移|上移)\s*{_NUMBER_RE}\s*(?:像素|px)?",
                r"(?:稍微|略微|微微|轻轻|稍)?(?:向上(?:移动|微移|移)|往上(?:移动|微移|移)|上微移|上移)(?:一点儿?|一些|些许|些)?",
                1,
                -1.0,
                "上移",
            ),
        ]
        for explicit_pattern, fuzzy_pattern, axis, sign, label in move_patterns:
            m = re.search(explicit_pattern, text, re.IGNORECASE)
            if m:
                delta = float(m.group(1))
                shape["offset"][axis] = _round2(shape["offset"][axis] + sign * delta)
                shape_changed = True
                actions.append(f"{label} {delta:g}px")
            elif re.search(fuzzy_pattern, text):
                delta = DEFAULT_FUZZY_MOVE_PX
                shape["offset"][axis] = _round2(shape["offset"][axis] + sign * delta)
                shape_changed = True
                actions.append(f"{label} {delta:g}px")

        enlarge_match = re.search(rf"(?:放大|变大)\s*{_NUMBER_RE}\s*%", text)
        if enlarge_match:
            pct = float(enlarge_match.group(1))
            factor = 1.0 + pct / 100.0
            shape["scale"][0] = _round2(_clamp(shape["scale"][0] * factor, SCALE_MIN, SCALE_MAX))
            shape["scale"][1] = _round2(_clamp(shape["scale"][1] * factor, SCALE_MIN, SCALE_MAX))
            shape_changed = True
            actions.append(f"放大 {pct:g}%")
        elif re.search(r"(?:稍微|略微|微微|轻轻|稍)?(?:放大|变大)(?:一点儿?|一些|些许|些)?", text):
            pct = DEFAULT_FUZZY_SCALE_PCT
            factor = 1.0 + pct / 100.0
            shape["scale"][0] = _round2(_clamp(shape["scale"][0] * factor, SCALE_MIN, SCALE_MAX))
            shape["scale"][1] = _round2(_clamp(shape["scale"][1] * factor, SCALE_MIN, SCALE_MAX))
            shape_changed = True
            actions.append(f"放大 {pct:g}%")

        shrink_match = re.search(rf"(?:缩小|变小)\s*{_NUMBER_RE}\s*%", text)
        if shrink_match:
            pct = float(shrink_match.group(1))
            factor = max(0.1, 1.0 - pct / 100.0)
            shape["scale"][0] = _round2(_clamp(shape["scale"][0] * factor, SCALE_MIN, SCALE_MAX))
            shape["scale"][1] = _round2(_clamp(shape["scale"][1] * factor, SCALE_MIN, SCALE_MAX))
            shape_changed = True
            actions.append(f"缩小 {pct:g}%")
        elif re.search(r"(?:稍微|略微|微微|轻轻|稍)?(?:缩小|变小)(?:一点儿?|一些|些许|些)?", text):
            pct = DEFAULT_FUZZY_SCALE_PCT
            factor = max(0.1, 1.0 - pct / 100.0)
            shape["scale"][0] = _round2(_clamp(shape["scale"][0] * factor, SCALE_MIN, SCALE_MAX))
            shape["scale"][1] = _round2(_clamp(shape["scale"][1] * factor, SCALE_MIN, SCALE_MAX))
            shape_changed = True
            actions.append(f"缩小 {pct:g}%")

        widen_match = re.search(rf"(?:拉宽|变宽)\s*{_NUMBER_RE}\s*%", text)
        if widen_match:
            pct = float(widen_match.group(1))
            shape["scale"][0] = _round2(_clamp(shape["scale"][0] * (1.0 + pct / 100.0), SCALE_MIN, SCALE_MAX))
            shape_changed = True
            actions.append(f"拉宽 {pct:g}%")

        tall_match = re.search(rf"(?:拉高|变高)\s*{_NUMBER_RE}\s*%", text)
        if tall_match:
            pct = float(tall_match.group(1))
            shape["scale"][1] = _round2(_clamp(shape["scale"][1] * (1.0 + pct / 100.0), SCALE_MIN, SCALE_MAX))
            shape_changed = True
            actions.append(f"拉高 {pct:g}%")

        cw_match = re.search(rf"(?:顺时针旋转|顺时针转|向右旋转|向右转|右转)\s*{_NUMBER_RE}\s*度?", text)
        ccw_match = re.search(rf"(?:逆时针旋转|逆时针转|向左旋转|向左转|左转)\s*{_NUMBER_RE}\s*度?", text)
        rot_match = re.search(rf"(?:旋转|倾斜)\s*{_NUMBER_RE}\s*度", text)
        if cw_match:
            deg = float(cw_match.group(1))
            shape["angle"] = _round2(_clamp(shape["angle"] + deg, ANGLE_MIN, ANGLE_MAX))
            shape_changed = True
            actions.append(f"顺时针旋转 {deg:g}°")
        elif ccw_match:
            deg = float(ccw_match.group(1))
            shape["angle"] = _round2(_clamp(shape["angle"] - deg, ANGLE_MIN, ANGLE_MAX))
            shape_changed = True
            actions.append(f"逆时针旋转 {deg:g}°")
        elif rot_match:
            deg = float(rot_match.group(1))
            shape["angle"] = _round2(_clamp(shape["angle"] + deg, ANGLE_MIN, ANGLE_MAX))
            shape_changed = True
            actions.append(f"旋转 {deg:g}°")
        elif re.search(
            r"(?:稍微|略微|微微|轻轻|稍)?(?:顺时针旋转|顺时针转|向右旋转|向右转|右转)(?:一点儿?|一些|些许|些)?",
            text,
        ):
            deg = DEFAULT_FUZZY_ANGLE_DEG
            shape["angle"] = _round2(_clamp(shape["angle"] + deg, ANGLE_MIN, ANGLE_MAX))
            shape_changed = True
            actions.append(f"顺时针旋转 {deg:g}°")
        elif re.search(
            r"(?:稍微|略微|微微|轻轻|稍)?(?:逆时针旋转|逆时针转|向左旋转|向左转|左转)(?:一点儿?|一些|些许|些)?",
            text,
        ):
            deg = DEFAULT_FUZZY_ANGLE_DEG
            shape["angle"] = _round2(_clamp(shape["angle"] - deg, ANGLE_MIN, ANGLE_MAX))
            shape_changed = True
            actions.append(f"逆时针旋转 {deg:g}°")

        if shape_changed:
            layer["shape"] = shape

    # 4. Motion edits
    stop_motion = any(
        k in text
        for k in ("停止摆动", "不要摆动", "取消摆动", "关闭摆动", "停止运动", "停止晃动", "别摆动", "静止")
    )
    if stop_motion:
        if layer.get("color") is not None or layer.get("shape") is not None:
            layer["motion"] = None
        else:
            # Keep a valid zero-amplitude motion so the layer is not rejected as empty.
            layer["motion"] = {
                "amplitude": [0.0, 0.0],
                "hz": 0.5,
                "phase": 0.0,
                "kind": "sine",
                "channel": None,
            }
        actions.append("停止摆动")
    else:
        motion_changed = False
        prev_motion = layer.get("motion")
        motion = copy.deepcopy(prev_motion) if isinstance(prev_motion, dict) else {
            "amplitude": [0.0, 0.0],
            "hz": 1.0,
            "phase": 0.0,
            "kind": "sine",
            "channel": None,
        }

        if any(k in text for k in ("左右摆动", "水平摆动", "左右晃动", "左右摇摆")):
            motion["kind"] = "sine"
            motion["channel"] = None
            amp_x = abs(motion["amplitude"][0]) if abs(motion["amplitude"][0]) > 0.0 else 12.0
            motion["amplitude"] = [_round2(amp_x), 0.0]
            motion_changed = True
            actions.append("左右摆动")
        elif any(k in text for k in ("上下摆动", "上下浮动", "垂直摆动", "上下晃动")):
            motion["kind"] = "sine"
            motion["channel"] = None
            amp_y = abs(motion["amplitude"][1]) if abs(motion["amplitude"][1]) > 0.0 else 12.0
            motion["amplitude"] = [0.0, _round2(amp_y)]
            motion_changed = True
            actions.append("上下摆动")
        elif any(k in text for k in ("绕圈", "画圈", "圆周运动", "轨道运动")):
            motion["kind"] = "orbit"
            motion["channel"] = None
            amp = max(abs(motion["amplitude"][0]), abs(motion["amplitude"][1]), 10.0)
            motion["amplitude"] = [_round2(amp), _round2(amp)]
            motion_changed = True
            actions.append("绕圈运动")

        hz_match = re.search(
            rf"(?:每秒(?:摆动|晃动|摇摆|运动)?\s*{_NUMBER_RE}\s*次|{_NUMBER_RE}\s*(?:次/秒|hz)|频率\s*{_NUMBER_RE})",
            text,
            re.IGNORECASE,
        )
        if hz_match:
            raw_hz = next(g for g in hz_match.groups() if g is not None)
            hz_val = _clamp(float(raw_hz), HZ_MIN, HZ_MAX)
            motion["hz"] = _round2(hz_val)
            motion["channel"] = None
            if motion["amplitude"] == [0.0, 0.0]:
                motion["amplitude"] = [10.0, 0.0]
            motion_changed = True
            actions.append(f"频率 {motion['hz']:g}Hz")
        elif any(k in text for k in ("摆动", "晃动", "摇摆", "抖动")) and not motion_changed:
            motion["kind"] = "sine"
            motion["channel"] = None
            if motion["amplitude"] == [0.0, 0.0]:
                motion["amplitude"] = [10.0, 0.0]
            motion_changed = True
            actions.append("摆动")

        amp_match = re.search(rf"(?:幅度|振幅)\s*{_NUMBER_RE}\s*(?:像素|px)?", text, re.IGNORECASE)
        if amp_match:
            amp_val = abs(float(amp_match.group(1)))
            if motion["kind"] == "orbit":
                motion["amplitude"] = [_round2(amp_val), _round2(amp_val)]
            elif abs(motion["amplitude"][1]) > abs(motion["amplitude"][0]):
                motion["amplitude"] = [0.0, _round2(amp_val)]
            else:
                motion["amplitude"] = [_round2(amp_val), 0.0]
            motion_changed = True
            actions.append(f"振幅 {amp_val:g}px")

        if motion_changed:
            layer["motion"] = motion

    if not actions:
        return {
            "ok": False,
            "error": "本地规则无法理解该指令，请尝试描述改色、形变（移动/缩放/旋转）或摆动等操作。",
        }

    _fit_displacement_budget(layer)
    try:
        validated = _validate_layer(layer, bound_key)
    except ValueError as exc:
        return {"ok": False, "error": f"本地规则生成的参数无效: {exc}"}

    summary = "本地规则：" + "，".join(actions)
    return {
        "ok": True,
        "layer": validated,
        "summary": summary[:MAX_SUMMARY_LEN],
        "engine": "local-rules",
    }


class _NoRedirectHandler(urllib.request.HTTPRedirectHandler):
    """Block all HTTP redirects to prevent leaking Authorization headers."""

    def redirect_request(self, req: Any, fp: Any, code: int, msg: str, headers: Any, newurl: str) -> Any:
        raise urllib.error.HTTPError(req.full_url, code, "禁止重定向以防止凭据泄露", headers, fp)


def _strip_json_fence(content: str) -> str:
    stripped = content.strip()
    if stripped.startswith("```"):
        lines = stripped.splitlines()
        if len(lines) >= 2 and lines[-1].strip() == "```":
            return "\n".join(lines[1:-1]).strip()
    return stripped


def _is_loopback_host(hostname: str | None) -> bool:
    """Return True if hostname is localhost or a loopback IP address."""
    if not hostname:
        return False
    host = hostname.strip().lower().rstrip(".")
    if host == "localhost":
        return True
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


def _plan_remote(
    text: str,
    base_layer: dict[str, Any],
    bound_key: dict[str, Any],
    url: str,
) -> dict[str, Any]:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        return {"ok": False, "error": "VOXLET_AI_URL 必须是有效的 http/https 地址"}
    if parsed.scheme == "http" and not _is_loopback_host(parsed.hostname):
        return {"ok": False, "error": "非回环的 VOXLET_AI_URL 必须使用 https"}

    model = os.environ.get("VOXLET_AI_MODEL", "").strip() or "gpt-4o-mini"
    api_key = os.environ.get("VOXLET_AI_KEY", "").strip()

    # Strip local key before sending layer state to any remote model.
    stripped_layer = {
        "radius": base_layer.get("radius", DEFAULT_RADIUS),
        "color": base_layer.get("color"),
        "shape": base_layer.get("shape"),
        "motion": base_layer.get("motion"),
    }

    system_prompt = (
        "You are a particle layer parameter planner. Return ONLY a JSON object with keys "
        '"layer" and "summary" (short Chinese summary). '
        "layer must contain ONLY: radius (12..400), color (null or {rgb:[0..255,0..255,0..255], "
        'scope:"point"|"brush"|"part", mix:0..1, tint:bool}), shape (null or {offset:[x,y], '
        "scale:[0.75..1.25,0.75..1.25], angle:-30..30}), motion (null or {amplitude:[x,y], "
        'hz:0.05..4, phase:-360..360, kind:"sine"|"orbit", channel:null|string}). '
        "Ensure abs(offset[i]) + abs(amplitude[i]) <= radius * 0.35 for i in 0,1. "
        "At least one of color, shape, motion must be non-null. Never include key or code."
    )
    user_payload = json.dumps(
        {"instruction": text, "current_layer": stripped_layer},
        ensure_ascii=False,
    )
    body = json.dumps(
        {
            "model": model,
            "temperature": 0.0,
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_payload},
            ],
        },
        ensure_ascii=False,
    ).encode("utf-8")

    headers = {
        "Content-Type": "application/json",
        "Accept": "application/json",
    }
    if api_key:
        headers["Authorization"] = f"Bearer {api_key}"

    req = urllib.request.Request(url, data=body, headers=headers, method="POST")
    opener = urllib.request.build_opener(_NoRedirectHandler())
    try:
        with opener.open(req, timeout=HTTP_TIMEOUT_SECS) as resp:
            raw_bytes = resp.read(MAX_RESPONSE_BYTES + 1)
    except urllib.error.HTTPError as exc:
        return {"ok": False, "error": f"远端模型请求失败 (HTTP {exc.code})"}
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        return {"ok": False, "error": f"远端模型连接失败: {exc}"}

    if len(raw_bytes) > MAX_RESPONSE_BYTES:
        return {"ok": False, "error": "远端模型响应超过大小限制"}

    try:
        payload = json.loads(raw_bytes.decode("utf-8"))
        content = payload["choices"][0]["message"]["content"]
        if not isinstance(content, str):
            raise ValueError("模型返回内容不是字符串")
        result = json.loads(_strip_json_fence(content))
    except (UnicodeDecodeError, json.JSONDecodeError, KeyError, IndexError, TypeError, ValueError) as exc:
        return {"ok": False, "error": f"远端模型返回格式无效: {exc}"}

    if not isinstance(result, dict):
        return {"ok": False, "error": "远端模型返回结果必须是 JSON 对象"}

    raw_layer = result.get("layer")
    if not isinstance(raw_layer, dict):
        return {"ok": False, "error": "远端模型缺少有效的 layer 对象"}

    # Always strip any model-supplied key and bind the exact local key.
    candidate = {k: v for k, v in raw_layer.items() if k != "key"}
    try:
        validated = _validate_layer(candidate, bound_key)
    except ValueError as exc:
        return {"ok": False, "error": f"远端模型参数校验失败: {exc}"}

    summary = result.get("summary")
    if not isinstance(summary, str) or not summary.strip():
        summary = "远端模型已生成修改方案"
    summary = summary.strip()[:MAX_SUMMARY_LEN]

    return {
        "ok": True,
        "layer": validated,
        "summary": summary,
        "engine": f"remote:{model}",
    }


def plan(text: str, layer: dict[str, Any] | None) -> dict[str, Any]:
    """Plan a validated particle Layer update from a user instruction."""
    if not isinstance(text, str):
        return {"ok": False, "error": "指令必须是字符串"}
    cleaned = text.strip()
    if not cleaned:
        return {"ok": False, "error": "请输入编辑指令"}
    if len(cleaned) > MAX_TEXT_LEN:
        return {"ok": False, "error": f"指令长度不能超过 {MAX_TEXT_LEN} 个字符"}

    if not isinstance(layer, dict):
        return {"ok": False, "error": "请先选择一个粒子或部件"}

    try:
        bound_key = _validate_key(layer.get("key"))
        base_layer = _validate_layer(layer, bound_key, allow_empty=True)
    except ValueError as exc:
        return {"ok": False, "error": f"当前图层状态无效: {exc}"}

    ai_url = os.environ.get("VOXLET_AI_URL", "").strip()
    if ai_url:
        return _plan_remote(cleaned, base_layer, bound_key, ai_url)
    return _plan_offline(cleaned, base_layer, bound_key)
