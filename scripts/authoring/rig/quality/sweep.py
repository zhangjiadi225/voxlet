"""Per-field knot anchor sweep generator for particle rig quality inspection."""

from __future__ import annotations

from itertools import combinations, product
from typing import Any

MAX_SWEEP_CONTROLS = 4096
MAX_INTERACTION_CONTROLS = 100_000


def sweep_controls(spec: dict[str, Any]) -> list[dict[str, float]]:
    """Build deterministic, deduplicated control frames across each field's axis knots."""
    controls: list[dict[str, float]] = [{}]
    seen: set[tuple[tuple[str, float], ...]] = {()}

    for field in spec.get("fields") or ():
        axes = field.get("axes") or ()
        if not axes:
            continue

        channels: list[str] = []
        axis_knots: list[list[float]] = []
        for axis in axes:
            channels.append(str(axis["channel"]))
            knots = list(dict.fromkeys(float(v) or 0.0 for v in axis["knots"]))
            if 0.0 not in knots:
                knots.append(0.0)
            axis_knots.append(knots)

        for values in product(*axis_knots):
            frame = {ch: val for ch, val in zip(channels, values) if val != 0.0}
            key = tuple(sorted(frame.items()))
            if key in seen:
                continue
            if len(controls) >= MAX_SWEEP_CONTROLS:
                raise ValueError(
                    f"sweep_controls exceeded maximum of {MAX_SWEEP_CONTROLS} unique combinations"
                )
            seen.add(key)
            controls.append(frame)

    return controls


def interaction_controls(spec: dict[str, Any]) -> list[dict[str, float]]:
    """Build deterministic 2- and 3-channel endpoint interaction frames per layer."""
    layer_channels: dict[bool, set[str]] = {False: set(), True: set()}
    for field in spec.get("fields") or ():
        is_local = bool(field.get("local", False))
        for axis in field.get("axes") or ():
            layer_channels[is_local].add(str(axis["channel"]))

    spec_channels = spec.get("channels") or {}
    endpoints: dict[str, list[float]] = {}
    for ch in layer_channels[False] | layer_channels[True]:
        lo, hi = spec_channels[ch]
        vals = [v for v in (float(lo), float(hi)) if v != 0.0]
        if vals:
            endpoints[ch] = vals

    controls: list[dict[str, float]] = []
    seen: set[tuple[tuple[str, float], ...]] = set()

    for is_local in (False, True):
        channels = sorted(ch for ch in layer_channels[is_local] if ch in endpoints)
        for size in (2, 3):
            for combo in combinations(channels, size):
                for values in product(*(endpoints[ch] for ch in combo)):
                    frame = dict(zip(combo, values))
                    key = tuple(frame.items())
                    if key in seen:
                        continue
                    if len(controls) >= MAX_INTERACTION_CONTROLS:
                        raise ValueError(
                            "interaction_controls exceeded maximum of "
                            f"{MAX_INTERACTION_CONTROLS} unique combinations"
                        )
                    seen.add(key)
                    controls.append(frame)

    return controls
