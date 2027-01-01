"""Looped 2D/3D semantic motion clips for paired Voxlet figure rigs.

Contact timing summary (all clips 2.56-3.12 s, <=80 ms beat step, <=200 beats total):
- All clips: feet stay grounded via exact analytic compensation of body tx/ty/roll/scale;
  shoulders stay attached near bind pivots (translation norm <= min(2 px, 18% limb length)),
  using 3D pitch/yaw to swing arms forward in +d and roll to aim in 2D; eyeblinks stay in
  front of the curved face surface.
- idle  (2880 ms): smooth breath apex 1440 ms; natural blink apex 1760 ms (1680-1920 ms).
- work  (2720 ms): inward typing bursts 480-1200 ms & 1440-2160 ms (320 ms L/R stroke
  period, alternating taps every 160 ms); focus blink 1280-1440 ms (apex 1360 ms).
- think (3120 ms): screen-right wrist reaches chin at 640 ms via constrained 3D shoulder
  rotations + tiny shift, holds 640-2320 ms, releases 2320-3120 ms; blink 1600 ms.
- happy (2560 ms): anticipation dip 240 ms, bounce peaks 640 & 1440 ms, rebound dip
  1040 ms, soft settle 2080 ms; smiling closed eyes 400-1920 ms.
- sad   (3120 ms): droop hold 720-2400 ms with low clasped hands clearing apron,
  heavy blink closed hold 1280-1440 ms, sigh trough 1840 ms.
"""

from __future__ import annotations

import math
from typing import Any

import numpy as np

from .kinematics import matrices, rest

_TAU = 2.0 * math.pi
_MIN_SCALE = 0.05


def _clamp(val: float, lo: float, hi: float) -> float:
    return lo if val < lo else (min(val, hi))


def _smootherstep(edge0: float, edge1: float, x: float) -> float:
    if edge1 <= edge0:
        return 1.0 if x >= edge1 else 0.0
    t = _clamp((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0)


def _window(t: float, t_in0: float, t_in1: float, t_out0: float, t_out1: float) -> float:
    """Smooth 0->1->0 plateau with C2 endpoints."""
    return _smootherstep(t_in0, t_in1, t) * (1.0 - _smootherstep(t_out0, t_out1, t))


def _pulse(t: float, start: float, peak: float, end: float) -> float:
    """Smooth 0->1->0 single peak."""
    if t <= start or t >= end:
        return 0.0
    if t <= peak:
        return _smootherstep(start, peak, t)
    return 1.0 - _smootherstep(peak, end, t)


def _wrap_deg(angle: float) -> float:
    return (angle + 180.0) % 360.0 - 180.0


def _rot_scale(
    roll: float, pitch: float, yaw: float, sx: float, sy: float, sd: float
) -> np.ndarray:
    cr, sr = math.cos(math.radians(roll)), math.sin(math.radians(roll))
    cp, sp = math.cos(math.radians(pitch)), math.sin(math.radians(pitch))
    cy, sy_ = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    rz = np.array([[cr, -sr, 0.0], [sr, cr, 0.0], [0.0, 0.0, 1.0]], dtype=np.float64)
    rx = np.array([[1.0, 0.0, 0.0], [0.0, cp, -sp], [0.0, sp, cp]], dtype=np.float64)
    ry = np.array([[cy, 0.0, sy_], [0.0, 1.0, 0.0], [-sy_, 0.0, cy]], dtype=np.float64)
    return rz @ rx @ ry @ np.diag([sx, sy, sd])


def _set(
    pose: dict[str, list[float]],
    part: str,
    tx: float = 0.0,
    ty: float = 0.0,
    td: float = 0.0,
    roll: float = 0.0,
    pitch: float = 0.0,
    yaw: float = 0.0,
    sx: float = 1.0,
    sy: float = 1.0,
    sd: float = 1.0,
) -> None:
    if part in pose:
        pose[part] = [
            float(tx),
            float(ty),
            float(td),
            float(roll),
            float(pitch),
            float(yaw),
            float(max(sx, _MIN_SCALE)),
            float(max(sy, _MIN_SCALE)),
            float(max(sd, _MIN_SCALE)),
        ]


def _metrics(g: dict[str, Any]) -> dict[str, float]:
    x0, y0, x1, y1 = [float(v) for v in g["bounds"]]
    char_w = max(x1 - x0, 1.0)
    char_h = max(y1 - y0, 1.0)
    lm = g["landmarks"]
    eye_l = lm["eye_l"]
    eye_r = lm["eye_r"]
    eye_span = max(math.hypot(eye_r[0] - eye_l[0], eye_r[1] - eye_l[1]), 0.15 * char_w)
    params = g.get("params", {})
    return {
        "char_w": char_w,
        "char_h": char_h,
        "eye_span": eye_span,
        "head_depth": max(float(params.get("head_depth", 0.22 * char_w)), 1.0),
        "body_depth": max(float(params.get("body_depth", 0.20 * char_w)), 1.0),
        "arm_depth": max(float(params.get("arm_depth", 0.08 * char_w)), 1.0),
    }


def _compensate_feet(g: dict[str, Any], pose: dict[str, list[float]]) -> None:
    """Keep foot_l/foot_r planted by analytically inverting parent body transform."""
    mats = matrices(g, pose, flat=False)
    parts = g["parts"]
    lm = g["landmarks"]
    for foot in ("foot_l", "foot_r"):
        if foot not in parts or foot not in pose:
            continue
        parent = parts[foot].get("parent")
        if not parent or parent not in mats:
            continue
        m_parent = mats[parent]
        p_f = np.array(parts[foot]["pivot"], dtype=np.float64)
        c_xy = lm.get(foot)
        c_f = (
            np.array([float(c_xy[0]), float(c_xy[1]), p_f[2]], dtype=np.float64)
            if c_xy is not None
            else p_f.copy()
        )
        p_pose = pose[parent]
        roll_f = -float(p_pose[3])
        pitch_f = -float(p_pose[4])
        yaw_f = -float(p_pose[5])
        sx_f = 1.0 / max(float(p_pose[6]), _MIN_SCALE)
        sy_f = 1.0 / max(float(p_pose[7]), _MIN_SCALE)
        sd_f = 1.0 / max(float(p_pose[8]), _MIN_SCALE)
        c_local = (np.linalg.inv(m_parent) @ np.array([c_f[0], c_f[1], c_f[2], 1.0]))[:3]
        rs_f = _rot_scale(roll_f, pitch_f, yaw_f, sx_f, sy_f, sd_f)
        t_f = c_local - p_f - rs_f @ (c_f - p_f)
        _set(pose, foot, t_f[0], t_f[1], t_f[2], roll_f, pitch_f, yaw_f, sx_f, sy_f, sd_f)


def _surface_depth(g: dict[str, Any], key: str, default: float) -> float:
    depths = g.get("surface_depths")
    if isinstance(depths, dict) and key in depths:
        val = float(depths[key])
        if math.isfinite(val):
            return val
    return float(default)


def _clamp_vec_norm(vec: np.ndarray, max_norm: float) -> np.ndarray:
    norm = float(np.linalg.norm(vec))
    if norm <= max_norm or norm <= 1e-9:
        return vec.copy()
    return vec * (max_norm / norm)


def _arm_rest_vec(
    g: dict[str, Any], m: dict[str, float], part: str, wrist_key: str
) -> tuple[np.ndarray, np.ndarray]:
    p_a = np.array(g["parts"][part]["pivot"], dtype=np.float64)
    w_xy = g["landmarks"][wrist_key]
    w_d = _surface_depth(g, wrist_key, float(p_a[2]) + 0.35 * m["arm_depth"])
    w = np.array([float(w_xy[0]), float(w_xy[1]), w_d], dtype=np.float64)
    return p_a, w - p_a


def _arm_max_shift(v_rest: np.ndarray) -> float:
    return min(2.0, 0.18 * max(float(np.linalg.norm(v_rest)), 1.0))


def _aim_arm_roll(
    v_rest: np.ndarray, p_a: np.ndarray, target_x: float, pitch: float, yaw: float
) -> float:
    """Compute signed roll (deg) aiming pitch/yaw-rotated arm toward target_x below shoulder."""
    u = _rot_scale(0.0, pitch, yaw, 1.0, 1.0, 1.0) @ v_rest
    r_xy = max(math.hypot(float(u[0]), float(u[1])), 1.0)
    dx = _clamp(target_x - float(p_a[0]), -0.82 * r_xy, 0.82 * r_xy)
    dy = math.sqrt(max(r_xy * r_xy - dx * dx, 0.18 * r_xy * r_xy))
    return _wrap_deg(math.degrees(math.atan2(dy, dx) - math.atan2(float(u[1]), float(u[0]))))


def _inward_roll(u_xy: np.ndarray, targ_xy: np.ndarray, side: float) -> float:
    roll = _wrap_deg(
        math.degrees(
            math.atan2(float(targ_xy[1]), float(targ_xy[0]))
            - math.atan2(float(u_xy[1]), float(u_xy[0]))
        )
    )
    if side >= 0.0 and roll < -15.0:
        roll += 360.0
    elif side < 0.0 and roll > 15.0:
        roll -= 360.0
    return roll


def _solve_think_arm_r(
    g: dict[str, Any], pose: dict[str, list[float]], m: dict[str, float], reach: float
) -> None:
    """Solve nearest reachable chin contact via constrained 3D shoulder rotations + tiny shift."""
    if reach <= 0.0 or "arm_r" not in pose or "head" not in g["parts"]:
        return
    mats = matrices(g, pose, flat=False)
    parts = g["parts"]
    lm = g["landmarks"]

    p_head = np.array(parts["head"]["pivot"], dtype=np.float64)
    chin_xy = lm["chin"]
    chin_d = _surface_depth(g, "chin", float(p_head[2]) + 0.28 * m["head_depth"])
    chin_rest = np.array([float(chin_xy[0]), float(chin_xy[1]), chin_d], dtype=np.float64)
    chin_world = (mats["head"] @ np.array([chin_rest[0], chin_rest[1], chin_rest[2], 1.0]))[:3]

    # Target slight +2 px front clearance at chin in camera-facing +d.
    target_world = chin_world + np.array([0.0, 0.0, 2.0], dtype=np.float64)

    arm_parent = parts["arm_r"].get("parent")
    m_parent = (
        mats[arm_parent] if arm_parent and arm_parent in mats else np.eye(4, dtype=np.float64)
    )
    target_local = (
        np.linalg.inv(m_parent) @ np.array([target_world[0], target_world[1], target_world[2], 1.0])
    )[:3]

    p_a, v_rest = _arm_rest_vec(g, m, "arm_r", "wrist_r")
    v_targ = target_local - p_a
    max_t = _arm_max_shift(v_rest)
    side = 1.0 if float(v_rest[0]) >= 0.0 else -1.0
    pitch_lo, pitch_hi = 0.0, 48.0
    yaw_lo, yaw_hi = (-42.0, 6.0) if side >= 0.0 else (-6.0, 42.0)
    agree_limit = min(5.5, 0.045 * m["char_h"])
    roll_flat = _inward_roll(v_rest[:2], v_targ[:2], side)

    def eval_cand(pitch: float, yaw: float) -> tuple[float, float, float, float, np.ndarray]:
        u = _rot_scale(0.0, pitch, yaw, 1.0, 1.0, 1.0) @ v_rest
        roll_3d = _inward_roll(u[:2], v_targ[:2], side)
        roll = 0.85 * roll_3d + 0.15 * roll_flat
        rz = _rot_scale(roll, 0.0, 0.0, 1.0, 1.0, 1.0)
        w_3d = rz @ u
        w_flat_xy = (rz @ v_rest)[:2]
        t_vec = _clamp_vec_norm(v_targ - w_3d, max_t)
        res_3d = float(np.linalg.norm(v_targ - (w_3d + t_vec)))
        res_flat = float(np.linalg.norm(v_targ[:2] - (w_flat_xy + t_vec[:2])))
        agree_xy = float(np.linalg.norm(u[:2] - v_rest[:2]))
        over = max(0.0, agree_xy - agree_limit)
        cost = (
            res_3d
            + 0.25 * res_flat
            + 0.15 * agree_xy
            + 4.0 * over * over
            + 0.015 * (abs(pitch) + abs(yaw))
        )
        return cost, pitch, yaw, roll, t_vec

    best = eval_cand(0.0, 0.0)
    for i in range(9):
        p_cand = pitch_lo + (pitch_hi - pitch_lo) * (i / 8.0)
        for j in range(9):
            y_cand = yaw_lo + (yaw_hi - yaw_lo) * (j / 8.0)
            cand = eval_cand(p_cand, y_cand)
            if cand[0] < best[0]:
                best = cand

    for step in (2.0, 0.5, 0.125):
        p0, y0 = best[1], best[2]
        for dp in (-step, 0.0, step):
            p_cand = _clamp(p0 + dp, pitch_lo, pitch_hi)
            for dy in (-step, 0.0, step):
                y_cand = _clamp(y0 + dy, yaw_lo, yaw_hi)
                cand = eval_cand(p_cand, y_cand)
                if cand[0] < best[0]:
                    best = cand

    _, pitch_best, yaw_best, roll_best, t_best = best
    _set(
        pose,
        "arm_r",
        tx=reach * t_best[0],
        ty=reach * t_best[1],
        td=reach * t_best[2],
        roll=reach * roll_best,
        pitch=reach * pitch_best,
        yaw=reach * yaw_best,
    )


def _sample_clip(g: dict[str, Any], duration_ms: int, step_ms: int, eval_fn) -> dict[str, Any]:
    beats = list(range(0, duration_ms + 1, step_ms))
    if beats[-1] != duration_ms:
        beats.append(duration_ms)
    m = _metrics(g)
    poses: list[dict[str, list[float]]] = []
    for idx, ms in enumerate(beats):
        if idx == 0 or idx == len(beats) - 1:
            poses.append(rest(g))
            continue
        pose = rest(g)
        eval_fn(g, pose, m, float(ms), float(duration_ms))
        _compensate_feet(g, pose)
        poses.append(pose)
    return {"beats_ms": beats, "poses": poses}


def _eval_idle(
    g: dict[str, Any], pose: dict[str, list[float]], m: dict[str, float], t: float, dur: float
) -> None:
    u = t / dur
    env = _window(t, 0.0, 240.0, dur - 240.0, dur)
    breath = 0.5 * (1.0 - math.cos(_TAU * u))
    breath_lag = 0.5 * (1.0 - math.cos(_TAU * ((t - 160.0) % dur) / dur)) * env
    sway = math.sin(_TAU * u) * env
    sway_lag = math.sin(_TAU * ((t - 160.0) % dur) / dur) * env

    ch, es = m["char_h"], m["eye_span"]
    _set(
        pose,
        "body",
        ty=-0.011 * ch * breath,
        roll=1.2 * sway,
        sx=1.0 - 0.009 * breath,
        sy=1.0 + 0.018 * breath,
    )
    _set(
        pose,
        "head",
        ty=-0.004 * ch * breath_lag,
        roll=-1.8 * sway_lag,
        pitch=2.2 * breath_lag,
        yaw=2.4 * sway,
    )
    _set(
        pose,
        "hair_l",
        ty=0.003 * ch * breath_lag,
        roll=3.2 * breath_lag + 2.0 * sway_lag,
        pitch=1.5 * breath_lag,
    )
    _set(
        pose,
        "hair_r",
        ty=0.003 * ch * breath_lag,
        roll=-3.2 * breath_lag + 2.0 * sway_lag,
        pitch=1.5 * breath_lag,
    )
    _set(pose, "accent", ty=-0.003 * ch * breath_lag, roll=-3.0 * sway_lag + 1.8 * breath_lag)

    blink = _pulse(t, 1680.0, 1760.0, 1920.0)
    eye_sy = 1.0 - 0.91 * blink
    gaze = _window(t, 560.0, 880.0, 1440.0, 1760.0)
    gaze_x = 0.036 * es * gaze
    eye_td = 1.2 * blink + 0.35 * gaze
    _set(pose, "eye_l", tx=gaze_x, td=eye_td, sx=1.0 + 0.03 * blink, sy=eye_sy)
    _set(pose, "eye_r", tx=gaze_x, td=eye_td, sx=1.0 + 0.03 * blink, sy=eye_sy)
    _set(pose, "mouth", sy=1.0 + 0.05 * breath)

    arm_ty = _clamp(0.004 * ch * breath_lag, -1.0, 1.0)
    _set(pose, "arm_l", ty=arm_ty, roll=4.5 * breath_lag + 1.2 * sway_lag, pitch=2.0 * breath_lag)
    _set(pose, "arm_r", ty=arm_ty, roll=-4.5 * breath_lag + 1.2 * sway_lag, pitch=2.0 * breath_lag)


def _eval_work(
    g: dict[str, Any], pose: dict[str, list[float]], m: dict[str, float], t: float, dur: float
) -> None:
    engage = _window(t, 0.0, 400.0, 2240.0, dur)
    burst1 = _window(t, 400.0, 480.0, 1120.0, 1240.0)
    burst2 = _window(t, 1360.0, 1440.0, 2080.0, 2200.0)
    typing = max(burst1, burst2)

    # 320 ms period -> alternating L/R wrist taps every 160 ms.
    stroke = math.sin(_TAU * (t - 480.0) / 320.0) * typing
    stroke_lag = math.sin(_TAU * (t - 560.0) / 320.0) * typing
    tap_l = max(0.0, stroke)
    tap_r = max(0.0, -stroke)

    ch, es = m["char_h"], m["eye_span"]
    _set(
        pose,
        "body",
        ty=0.011 * ch * engage + 0.004 * ch * (tap_l + tap_r),
        roll=1.4 * stroke,
        sx=1.0 + 0.012 * engage,
        sy=1.0 - 0.016 * engage,
    )
    _set(
        pose,
        "head",
        ty=0.012 * ch * engage + 0.003 * ch * abs(stroke),
        roll=-1.8 * stroke_lag,
        pitch=-5.5 * engage - 1.0 * (tap_l + tap_r),
        yaw=2.5 * stroke_lag,
    )
    _set(pose, "hair_l", roll=-2.5 * engage - 2.6 * stroke_lag, pitch=-5.0 * engage)
    _set(pose, "hair_r", roll=2.5 * engage - 2.6 * stroke_lag, pitch=-5.0 * engage)
    _set(pose, "accent", ty=0.004 * ch * abs(stroke_lag), roll=3.2 * stroke_lag)

    blink = _pulse(t, 1280.0, 1360.0, 1440.0)
    eye_sy = 1.0 - 0.91 * blink
    scan_x = (
        0.032
        * es
        * (
            burst1 * math.sin(_TAU * (t - 480.0) / 720.0)
            + burst2 * math.sin(_TAU * (t - 1440.0) / 720.0)
        )
    )
    gaze_y = 0.052 * es * engage
    eye_td = 1.2 * blink + 0.4 * engage
    _set(pose, "eye_l", tx=scan_x, ty=gaze_y, td=eye_td, sy=eye_sy)
    _set(pose, "eye_r", tx=scan_x, ty=gaze_y, td=eye_td, sy=eye_sy)
    _set(pose, "mouth", sx=1.0 - 0.06 * engage, sy=1.0 - 0.12 * engage)

    # Swing arms forward in +d via positive pitch & inward yaw, aim hands together in 2D via roll.
    if "arm_l" in g["parts"] and "arm_r" in g["parts"]:
        p_l, v_l = _arm_rest_vec(g, m, "arm_l", "wrist_l")
        p_r, v_r = _arm_rest_vec(g, m, "arm_r", "wrist_r")
        center_x = 0.5 * (float(p_l[0]) + float(p_r[0]))
        sh_span = max(abs(float(p_r[0]) - float(p_l[0])), 4.0)

        pitch_l = 19.5 * engage - 4.0 * tap_l + 2.5 * tap_r
        pitch_r = 19.5 * engage - 4.0 * tap_r + 2.5 * tap_l
        yaw_l = 11.0 * engage
        yaw_r = -11.0 * engage
        roll_l_in = _aim_arm_roll(v_l, p_l, center_x - 0.28 * sh_span, 19.5, 11.0)
        roll_r_in = _aim_arm_roll(v_r, p_r, center_x + 0.28 * sh_span, 19.5, -11.0)

        max_tl = min(1.0, _arm_max_shift(v_l))
        max_tr = min(1.0, _arm_max_shift(v_r))
        _set(
            pose,
            "arm_l",
            ty=_clamp(0.006 * ch * (tap_l - 0.5 * tap_r), -max_tl, max_tl),
            roll=roll_l_in * engage + 5.5 * tap_l - 3.5 * tap_r,
            pitch=pitch_l,
            yaw=yaw_l,
        )
        _set(
            pose,
            "arm_r",
            ty=_clamp(0.006 * ch * (tap_r - 0.5 * tap_l), -max_tr, max_tr),
            roll=roll_r_in * engage - 5.5 * tap_r + 3.5 * tap_l,
            pitch=pitch_r,
            yaw=yaw_r,
        )


def _eval_think(
    g: dict[str, Any], pose: dict[str, list[float]], m: dict[str, float], t: float, dur: float
) -> None:
    hold = _window(t, 0.0, 640.0, 2320.0, dur)
    ponder = math.sin(_TAU * (t - 640.0) / 1680.0) * _window(t, 640.0, 880.0, 2080.0, 2320.0)
    ponder_lag = math.sin(_TAU * (t - 800.0) / 1680.0) * _window(t, 640.0, 880.0, 2080.0, 2320.0)

    ch, es = m["char_h"], m["eye_span"]
    _set(
        pose,
        "body",
        ty=-0.006 * ch * hold + 0.004 * ch * ponder,
        roll=-2.0 * hold - 0.7 * ponder,
        sx=1.0 - 0.006 * hold,
        sy=1.0 + 0.010 * hold,
    )
    _set(
        pose,
        "head",
        ty=-0.004 * ch * hold,
        roll=9.5 * hold + 1.5 * ponder,
        pitch=3.4 * hold + 0.6 * ponder,
        yaw=-4.2 * hold - 0.8 * ponder,
    )
    _set(pose, "hair_l", roll=-4.8 * hold - 1.8 * ponder_lag, pitch=2.5 * hold)
    _set(pose, "hair_r", roll=3.2 * hold - 1.8 * ponder_lag, pitch=2.0 * hold)
    _set(pose, "accent", ty=-0.004 * ch * hold, roll=4.2 * hold + 2.0 * ponder_lag)

    blink = _pulse(t, 1520.0, 1600.0, 1760.0)
    eye_sy = 1.0 - 0.91 * blink
    eye_td = 1.2 * blink + 1.2 * hold
    _set(pose, "eye_l", tx=-0.042 * es * hold, ty=-0.056 * es * hold, td=eye_td, sy=eye_sy)
    _set(pose, "eye_r", tx=-0.042 * es * hold, ty=-0.056 * es * hold, td=eye_td, sy=eye_sy)
    _set(
        pose,
        "mouth",
        tx=0.022 * es * hold,
        ty=-0.008 * es * hold,
        sx=1.0 - 0.12 * hold,
        sy=1.0 - 0.14 * hold,
    )

    arm_l_ty = _clamp(0.004 * ch * hold, -0.8, 0.8)
    _set(
        pose,
        "arm_l",
        ty=arm_l_ty,
        roll=-16.0 * hold - 2.0 * ponder_lag,
        pitch=10.0 * hold,
        yaw=6.0 * hold,
    )
    _solve_think_arm_r(g, pose, m, hold)


def _eval_happy(
    g: dict[str, Any], pose: dict[str, list[float]], m: dict[str, float], t: float, dur: float
) -> None:
    joy = _window(t, 160.0, 400.0, 1920.0, 2320.0)
    dip0 = _pulse(t, 0.0, 240.0, 440.0)
    hop1 = _pulse(t, 320.0, 640.0, 960.0)
    dip1 = _pulse(t, 800.0, 1040.0, 1280.0)
    hop2 = _pulse(t, 1120.0, 1440.0, 1840.0)
    dip2 = _pulse(t, 1760.0, 2080.0, dur)

    bounce = (hop1 + 0.92 * hop2) - (0.95 * dip0 + 0.78 * dip1 + 0.45 * dip2)
    bounce_lag = (
        _pulse(t, 400.0, 760.0, 1080.0)
        + 0.90 * _pulse(t, 1200.0, 1560.0, 1960.0)
        - 0.85 * _pulse(t, 80.0, 320.0, 560.0)
        - 0.75 * _pulse(t, 880.0, 1160.0, 1400.0)
    )
    tilt = hop1 - hop2

    ch, es = m["char_h"], m["eye_span"]
    _set(
        pose,
        "body",
        ty=-0.024 * ch * bounce,
        roll=-2.6 * tilt,
        sx=1.0 - 0.032 * bounce,
        sy=1.0 + 0.048 * bounce,
    )
    _set(
        pose,
        "head",
        ty=-0.008 * ch * bounce_lag,
        roll=-5.8 * tilt,
        pitch=4.5 * joy + 1.5 * bounce_lag,
        yaw=4.0 * tilt,
    )
    _set(
        pose,
        "hair_l",
        ty=0.008 * ch * bounce_lag,
        roll=8.5 * joy - 6.5 * bounce_lag,
        pitch=3.5 * joy,
    )
    _set(
        pose,
        "hair_r",
        ty=0.008 * ch * bounce_lag,
        roll=-8.5 * joy + 6.5 * bounce_lag,
        pitch=3.5 * joy,
    )
    _set(pose, "accent", ty=-0.009 * ch * bounce_lag, roll=-7.5 * tilt - 5.0 * bounce_lag)

    # Smiling closed eyes during the joyful peak, kept in front of curved face.
    eye_sy = 1.0 - 0.90 * joy
    eye_td = 1.2 * joy
    _set(pose, "eye_l", ty=-0.022 * es * joy, td=eye_td, sx=1.0 + 0.08 * joy, sy=eye_sy)
    _set(pose, "eye_r", ty=-0.022 * es * joy, td=eye_td, sx=1.0 + 0.08 * joy, sy=eye_sy)
    _set(pose, "mouth", ty=-0.016 * es * joy, sx=1.0 + 0.18 * joy, sy=1.0 + 0.28 * joy)

    # Arms raise out and up to the sides with slight forward 3D swing; shoulders stay attached.
    arm_wave = 60.0 * joy + 10.0 * (hop1 + hop2) - 10.0 * dip0 - 8.0 * dip1
    arm_ty = _clamp(-0.006 * ch * joy, -1.0, 1.0)
    _set(
        pose,
        "arm_l",
        ty=arm_ty,
        roll=arm_wave,
        pitch=10.0 * joy,
        yaw=6.0 * joy,
    )
    _set(
        pose,
        "arm_r",
        ty=arm_ty,
        roll=-arm_wave,
        pitch=10.0 * joy,
        yaw=-6.0 * joy,
    )


def _eval_sad(
    g: dict[str, Any], pose: dict[str, list[float]], m: dict[str, float], t: float, dur: float
) -> None:
    droop = _window(t, 0.0, 720.0, 2400.0, dur)
    sigh_in = _pulse(t, 1040.0, 1360.0, 1680.0)
    sigh_out = _pulse(t, 1440.0, 1840.0, 2320.0)
    slump = droop + 0.28 * sigh_out - 0.16 * sigh_in
    slump_lag = _window(t, 120.0, 840.0, 2480.0, dur)

    ch, es = m["char_h"], m["eye_span"]
    _set(
        pose,
        "body",
        ty=0.024 * ch * slump,
        roll=-2.0 * droop - 0.8 * sigh_out,
        sx=1.0 + 0.016 * slump,
        sy=1.0 - 0.036 * slump,
    )
    _set(
        pose,
        "head",
        ty=0.016 * ch * slump,
        roll=-6.5 * droop - 1.5 * sigh_out,
        pitch=-6.0 * droop - 1.4 * sigh_out + 0.9 * sigh_in,
        yaw=-3.0 * droop,
    )
    _set(pose, "hair_l", ty=0.006 * ch * slump_lag, roll=-4.2 * slump_lag, pitch=-6.0 * slump_lag)
    _set(pose, "hair_r", ty=0.006 * ch * slump_lag, roll=4.2 * slump_lag, pitch=-6.0 * slump_lag)
    _set(pose, "accent", ty=0.008 * ch * slump_lag, roll=-7.5 * slump_lag)

    # Heavy blink (closed hold 1280-1440 ms) on top of droopy eyelids.
    blink = _window(t, 1120.0, 1280.0, 1440.0, 1600.0)
    base_eye_sy = 1.0 - 0.26 * droop
    eye_sy = base_eye_sy * (1.0 - blink) + 0.09 * blink
    eye_td = 0.6 * droop + 1.0 * blink
    _set(pose, "eye_l", ty=0.064 * es * droop, td=eye_td, sy=eye_sy)
    _set(pose, "eye_r", ty=0.064 * es * droop, td=eye_td, sy=eye_sy)
    _set(
        pose,
        "mouth",
        ty=0.024 * es * droop,
        sx=1.0 - 0.14 * droop,
        sy=1.0 - 0.24 * droop,
    )

    # Hands clasp inward low in front of apron via 3D pitch/yaw + inward roll, shoulders attached.
    if "arm_l" in g["parts"] and "arm_r" in g["parts"]:
        p_l, v_l = _arm_rest_vec(g, m, "arm_l", "wrist_l")
        p_r, v_r = _arm_rest_vec(g, m, "arm_r", "wrist_r")
        center_x = 0.5 * (float(p_l[0]) + float(p_r[0]))
        sh_span = max(abs(float(p_r[0]) - float(p_l[0])), 4.0)

        pitch_base = 22.0 * droop + 3.0 * sigh_out
        roll_l_in = _aim_arm_roll(v_l, p_l, center_x - 0.22 * sh_span, 22.0, 14.0)
        roll_r_in = _aim_arm_roll(v_r, p_r, center_x + 0.22 * sh_span, 22.0, -14.0)

        max_tl = min(1.2, _arm_max_shift(v_l))
        max_tr = min(1.2, _arm_max_shift(v_r))
        _set(
            pose,
            "arm_l",
            ty=_clamp(0.008 * ch * slump, -max_tl, max_tl),
            roll=roll_l_in * droop - 2.5 * sigh_out,
            pitch=pitch_base,
            yaw=14.0 * droop,
        )
        _set(
            pose,
            "arm_r",
            ty=_clamp(0.008 * ch * slump, -max_tr, max_tr),
            roll=roll_r_in * droop + 2.5 * sigh_out,
            pitch=pitch_base,
            yaw=-14.0 * droop,
        )


def clips(g: dict[str, Any]) -> dict[str, dict[str, Any]]:
    """Build all 5 looped semantic performance clips for guide dictionary g."""
    specs: tuple[tuple[str, int, Any], ...] = (
        ("idle", 2880, _eval_idle),
        ("work", 2720, _eval_work),
        ("think", 3120, _eval_think),
        ("happy", 2560, _eval_happy),
        ("sad", 3120, _eval_sad),
    )
    return {name: _sample_clip(g, dur_ms, 80, fn) for name, dur_ms, fn in specs}
