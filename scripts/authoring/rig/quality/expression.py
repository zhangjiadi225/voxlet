from __future__ import annotations

from pathlib import Path
from typing import Any

from .playback import run_native
from .portrait import PRESETS, PROFILE, VISEMES, check_portrait

EPS = 1e-4
MOUTH_CHANNELS = ("mouth_open", "mouth_round", "smile")
NON_NEUTRAL = tuple(p for p in PRESETS if p != "neutral")


def _clamp(spec: dict[str, Any], ch: str, value: float) -> float:
    lo, hi = spec["channels"][ch]
    return max(float(lo), min(float(hi), value))


def _build_probes(spec: dict[str, Any]) -> list[tuple[str, dict[str, Any], dict[str, float], str]]:
    zeros = {ch: 0.0 for ch in spec["channels"]}
    probes: list[tuple[str, dict[str, Any], dict[str, float], str]] = [
        ("reset_init", {"op": "reset"}, dict(zeros), "Reset must clear all channels to 0."),
    ]

    def add_pose(
        name: str,
        hint: str,
        *,
        preset: str | None = None,
        viseme: str | None = None,
        controls: dict[str, float] | None = None,
    ) -> None:
        req: dict[str, Any] = {"op": "pose"}
        expected = dict(zeros)
        if preset is not None:
            req["weights"] = {preset: 1.0}
            for ch, raw in spec["presets"][preset].items():
                expected[ch] = _clamp(spec, ch, float(raw))
        if viseme is not None:
            req["viseme"] = viseme
            req["amount"] = 1.0
            for ch, raw in spec["visemes"][viseme].items():
                expected[ch] = _clamp(spec, ch, float(raw))
        if controls:
            req["controls"] = dict(controls)
            for ch, raw in controls.items():
                expected[ch] = _clamp(spec, ch, float(raw))
        probes.append((name, req, expected, hint))

    for preset in PRESETS:
        add_pose(
            f"preset_{preset}",
            f"Preset '{preset}' must apply without activating blink.",
            preset=preset,
        )
        add_pose(
            f"preset_{preset}_wink_l",
            f"Left blink with '{preset}' must not activate blink_r.",
            preset=preset,
            controls={"blink_l": 1.0},
        )
        add_pose(
            f"preset_{preset}_wink_r",
            f"Right blink with '{preset}' must clear blink_l.",
            preset=preset,
            controls={"blink_r": 1.0},
        )

    add_pose(
        "blink_both",
        "Both-eye blink must drive blink_l and blink_r to 1.",
        preset=NON_NEUTRAL[0],
        controls={"blink_l": 1.0, "blink_r": 1.0},
    )
    add_pose(
        "gaze_direction",
        "Gaze controls must apply without residual blink.",
        controls={"gaze_x": 0.75, "gaze_y": -0.5},
    )
    probes.append(
        (
            "gaze_reset",
            {"op": "reset"},
            dict(zeros),
            "Reset must return gaze and blink channels to 0.",
        )
    )

    for idx, viseme in enumerate(VISEMES):
        vis_vals = spec["visemes"][viseme]
        override_ch = next(
            (ch for ch in MOUTH_CHANNELS if abs(float(vis_vals.get(ch, 0.0))) > EPS),
            "mouth_open",
        )
        override_val = 0.25 if abs(float(vis_vals.get(override_ch, 0.0)) - 0.25) > 0.1 else 0.75
        mood = NON_NEUTRAL[idx % len(NON_NEUTRAL)]
        add_pose(
            f"viseme_{viseme}",
            f"Viseme '{viseme}' must isolate eye channels and match its mouth pose.",
            viseme=viseme,
        )
        add_pose(
            f"viseme_{viseme}_override",
            f"Explicit controls must override viseme '{viseme}' and preset '{mood}'.",
            preset=mood,
            viseme=viseme,
            controls={override_ch: override_val, "blink_l": 0.5},
        )

    probes.extend(
        (
            (
                "transition_reset",
                {"op": "reset"},
                {"blink_l": 0.0, "blink_r": 0.0},
                "Reset before transition probe must clear blink channels.",
            ),
            (
                "transition_start",
                {"op": "pose", "controls": {"blink_l": 1.0}, "transition": 1.0},
                {"blink_l": 0.0, "blink_r": 0.0},
                "Non-zero transition must start from current pose.",
            ),
            (
                "transition_mid",
                {"op": "step", "dt": 0.5},
                {"blink_l": 0.5, "blink_r": 0.0},
                "Halfway smoothstep transition must reach 0.5.",
            ),
            (
                "transition_interrupt",
                {"op": "pose", "controls": {"blink_r": 1.0}, "transition": 1.0},
                {"blink_l": 0.5, "blink_r": 0.0},
                "Interrupting transition must preserve current pose without jump.",
            ),
            (
                "transition_interrupt_mid",
                {"op": "step", "dt": 0.5},
                {"blink_l": 0.25, "blink_r": 0.5},
                "Interrupted transition must blend smoothly toward new target.",
            ),
            (
                "transition_interrupt_end",
                {"op": "step", "dt": 0.5},
                {"blink_l": 0.0, "blink_r": 1.0},
                "Completed interrupted transition must leave no opposite-side residual.",
            ),
        )
    )
    return probes


def analyze_expression(spec: dict[str, Any], voxlet: str, rig: Path) -> dict[str, Any]:
    findings = list(check_portrait(spec))
    if any(item.get("severity") == "error" for item in findings):
        return {
            "profile": PROFILE,
            "static_checked": True,
            "dynamic_checked": False,
            "probes": 0,
            "skipped_reason": "static portrait-v1 check reported errors",
            "findings": findings,
        }

    probes = _build_probes(spec)
    replies = run_native(voxlet, rig, [req for _, req, _, _ in probes])
    if len(replies) != len(probes):
        raise ValueError(f"run_native returned {len(replies)} replies for {len(probes)} requests")

    for (name, _, expected, hint), actual_map in zip(probes, replies):
        for ch, exp_val in expected.items():
            if ch not in actual_map:
                findings.append(
                    {
                        "severity": "error",
                        "code": f"expression.{name}",
                        "message": f"Probe '{name}' missing expected channel '{ch}' in native reply.",
                        "hint": hint,
                        "probe": name,
                        "channel": ch,
                        "expected": exp_val,
                    }
                )
                continue
            act_val = float(actual_map[ch])
            if abs(act_val - exp_val) > EPS:
                findings.append(
                    {
                        "severity": "error",
                        "code": f"expression.{name}",
                        "message": (
                            f"Probe '{name}' channel '{ch}' expected {exp_val:.4g}, got {act_val:.4g}."
                        ),
                        "hint": hint,
                        "probe": name,
                        "channel": ch,
                        "expected": exp_val,
                        "actual": act_val,
                    }
                )

    return {
        "profile": PROFILE,
        "static_checked": True,
        "dynamic_checked": True,
        "probes": len(probes),
        "findings": findings,
    }
