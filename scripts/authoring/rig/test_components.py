"""Unit tests for all 8 generic recipe rig components on a synthetic geometric fixture."""

from __future__ import annotations

import itertools
import json
import tempfile
import unittest
from pathlib import Path
from typing import Any

import numpy as np

if __package__:
    from .recipe import brow, compile_recipe
else:
    from recipe import brow, compile_recipe

WIDTH, HEIGHT = 192, 160
LOCAL = [32, 20, 128, 104]
STEP = 4
BASE_END = WIDTH * HEIGHT * 6
DEFAULT_PARTS = ["", "slab_core", "orb_alpha", "bar_ridge", "patch_wing", "band_skirt", "guard_strip"]


def _make_geometric_fixture(
    part_names: list[str] | None = None,
) -> tuple[str, int, int, list[str], bytes, bytes]:
    """Build an in-memory 192x160 non-character geometric fixture."""
    names = list(DEFAULT_PARTS if part_names is None else part_names)
    rgba = np.zeros((HEIGHT, WIDTH, 4), dtype=np.uint8)
    owner = np.zeros((HEIGHT, WIDTH), dtype="<u2")
    for pid, ys, xs, color in (
        (1, slice(16, 148), slice(24, 168), (224, 206, 192, 255)),
        (4, slice(32, 124), slice(144, 180), (92, 136, 188, 255)),
        (5, slice(108, 146), slice(40, 152), (108, 162, 126, 255)),
        (3, slice(28, 35), slice(50, 90), (72, 58, 52, 255)),
        (6, slice(22, 26), slice(36, 48), (196, 118, 96, 255)),
    ):
        rgba[ys, xs] = color
        owner[ys, xs] = pid
    yy, xx = np.mgrid[0:HEIGHT, 0:WIDTH]
    dist2 = (xx - 72) ** 2 + (yy - 62) ** 2
    dot = dist2 <= 16 * 16
    rgba[dot] = (238, 242, 248, 255)
    rgba[dist2 <= 7 * 7] = (38, 46, 62, 255)
    owner[dot] = 2
    return (
        "geom_fixture_192x160",
        WIDTH,
        HEIGHT,
        names,
        np.ascontiguousarray(rgba, dtype=np.uint8).tobytes(),
        np.ascontiguousarray(owner, dtype="<u2").tobytes(),
    )


# name -> (kind, channels, config, param_mutation)
COMPONENT_CASES: dict[str, tuple[str, dict[str, list[float]], dict[str, Any], dict[str, Any]]] = {
    "pose": (
        "field",
        {"ch_turn": [-1.0, 1.0]},
        {
            "type": "pose",
            "box": [0, 0, WIDTH, HEIGHT],
            "pivot": [96, 80],
            "head_y": 40,
            "neck_y": 90,
            "foot_y": 150,
            "yaw": "ch_turn",
            "yaw_knots": 3,
            "margin": [24.0, 20.0, 24.0, 16.0],
            "yaw_shift": 4.0,
        },
        {"yaw_shift": 8.0},
    ),
    "strand": (
        "field",
        {"ch_sway": [-1.0, 1.0]},
        {
            "type": "strand",
            "channel": "ch_sway",
            "box": [120, 24, 184, 136],
            "pivot": [148, 32],
            "shift": [12.0, 0.0],
            "knots": 3,
        },
        {"shift": [24.0, 0.0]},
    ),
    "cloth": (
        "field",
        {"ch_flutter": [-1.0, 1.0]},
        {
            "type": "cloth",
            "channel": "ch_flutter",
            "box": [36, 100, 156, 152],
            "parts": ["band_skirt"],
            "pivot": [96, 104],
            "shift": [10.0, 0.0],
            "knots": 3,
        },
        {"shift": [20.0, 0.0]},
    ),
    "look": (
        "field",
        {"ch_aim_x": [-1.0, 1.0], "ch_aim_y": [-1.0, 1.0], "ch_squint": [-1.0, 1.0]},
        {
            "type": "look",
            "box": [40, 36, 104, 88],
            "gaze_x": "ch_aim_x",
            "gaze_y": "ch_aim_y",
            "lid": "ch_squint",
            "interior": ["orb_alpha"],
            "allow": ["orb_alpha", "slab_core"],
            "iris_center": [72, 62],
            "plateau_radii": [6, 6],
            "zero_radii": [14, 14],
            "gaze_amp": [6, 4],
            "samples": 3,
            "upper_curve": [[54, 54], [72, 48], [90, 54]],
            "lower_curve": [[54, 70], [72, 76], [90, 70]],
        },
        {"gaze_amp": [10, 4]},
    ),
    "brow": (
        "field",
        {"ch_ridge_y": [-1.0, 1.0], "ch_ridge_t": [-1.0, 1.0]},
        {
            "type": "brow",
            "channel": "ch_ridge_y",
            "tilt_channel": "ch_ridge_t",
            "box": [40, 22, 100, 42],
            "part": "bar_ridge",
            "skin": "slab_core",
            "inner": 1,
            "lift": 8.0,
            "knots": 3,
        },
        {"lift": 16.0},
    ),
    "blink": (
        "overlay",
        {"ch_shut": [0.0, 1.0]},
        {
            "type": "blink",
            "label": "ov_shutter",
            "channel": "ch_shut",
            "box": [44, 40, 100, 84],
            "eye_parts": ["orb_alpha"],
            "skin_parts": ["slab_core"],
            "protect_parts": ["guard_strip"],
            "open_upper": [[56, 54], [72, 48], [88, 54]],
            "open_lower": [[56, 70], [72, 76], [88, 70]],
            "closed": [[56, 62], [72, 64], [88, 62]],
            "lash_color": [30, 30, 40],
            "blink_samples": 3,
        },
        {"lash_color": [180, 40, 50]},
    ),
    "mouth": (
        "overlay",
        {"ch_jaw": [0.0, 1.0], "ch_puck": [0.0, 1.0], "ch_arc": [-1.0, 1.0]},
        {
            "type": "mouth",
            "label": "ov_slot",
            "box": [76, 90, 116, 114],
            "open": "ch_jaw",
            "round": "ch_puck",
            "smile": "ch_arc",
            "center": [96, 102],
            "width": 20,
            "max_open": 12,
            "cavity_color": [130, 45, 55],
        },
        {"cavity_color": [45, 130, 85]},
    ),
    "blush": (
        "overlay",
        {"ch_tint": [0.0, 1.0]},
        {
            "type": "blush",
            "label": "ov_glow",
            "channel": "ch_tint",
            "box": [104, 64, 144, 92],
            "center": [124, 78],
            "radius": [12, 8],
            "color": [230, 90, 110],
            "parts": ["slab_core"],
            "samples": 3,
        },
        {"color": [80, 180, 230]},
    ),
}


def _zero_combo_index(axes: list[dict[str, Any]]) -> int:
    for idx, vals in enumerate(itertools.product(*(a["knots"] for a in axes))):
        if all(v == 0.0 for v in vals):
            return idx
    raise AssertionError(f"all-zero knot combination missing in {axes}")


def _sample_count(axes: list[dict[str, Any]]) -> int:
    count = 1
    for axis_spec in axes:
        count *= len(axis_spec["knots"])
    return count


def _decode_field(entry: dict[str, Any], payload: bytes) -> np.ndarray:
    _, _, nx, ny = entry["rect"]
    n = _sample_count(entry["axes"])
    rel = entry["offset"] - BASE_END
    return np.frombuffer(payload[rel : rel + n * ny * nx * 4], dtype="<i2").reshape(n, ny, nx, 2)


def _decode_overlay(entry: dict[str, Any], payload: bytes) -> tuple[np.ndarray, np.ndarray]:
    _, _, w, h = entry["rect"]
    tx, ty = (w + 7) // 8, (h + 7) // 8
    n = _sample_count(entry["axes"])
    rel_t = entry["offset"] - BASE_END
    table = np.frombuffer(payload[rel_t : rel_t + n * ty * tx * 4], dtype="<u4").reshape(n, ty, tx)
    rel_k = entry["tiles"] - BASE_END
    tiles = np.frombuffer(payload[rel_k : rel_k + entry["tile_count"] * 256], dtype=np.uint8).reshape(
        entry["tile_count"], 8, 8, 4
    )
    return table, tiles


def _overlay_frame(entry: dict[str, Any], payload: bytes, idx: int) -> np.ndarray:
    _, _, w, h = entry["rect"]
    table, tiles = _decode_overlay(entry, payload)
    grid = tiles[table[idx]]
    return grid.transpose(0, 2, 1, 3, 4).reshape(table.shape[1] * 8, table.shape[2] * 8, 4)[:h, :w]


class RecipeComponentsTest(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.tmp_dir = Path(self._tmp.name)
        self._fixture = _make_geometric_fixture()

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def _compile(
        self,
        channels: dict[str, list[float]],
        components: list[dict[str, Any]],
        fixture: tuple[str, int, int, list[str], bytes, bytes] | None = None,
        name: str = "recipe.json",
    ) -> tuple[dict[str, Any], bytes]:
        data = self._fixture if fixture is None else fixture
        recipe = {
            "version": 1,
            "size": [WIDTH, HEIGHT],
            "local": LOCAL,
            "step": STEP,
            "channels": channels,
            "components": components,
        }
        path = self.tmp_dir / name
        path.write_text(json.dumps(recipe), encoding="utf-8")
        _, w, h, _, _, _, spec, payload = compile_recipe(
            path, self.tmp_dir, lambda _d, used_paths=None: data, []
        )
        self.assertEqual((w, h), (WIDTH, HEIGHT))
        return spec, payload

    def _assert_field_active(self, entry: dict[str, Any], payload: bytes) -> np.ndarray:
        arr = _decode_field(entry, payload)
        self.assertTrue(np.all(arr[_zero_combo_index(entry["axes"])] == 0), "neutral pose must be zero")
        self.assertTrue(np.any(arr != 0), "non-neutral pose must displace")
        return arr

    def _assert_overlay_active(self, entry: dict[str, Any], payload: bytes) -> None:
        table, tiles = _decode_overlay(entry, payload)
        self.assertTrue(
            np.all(table[_zero_combo_index(entry["axes"])] == 0), "neutral overlay must be transparent"
        )
        self.assertGreater(entry["tile_count"], 1, "overlay must produce non-empty tiles")
        self.assertTrue(np.any(table != 0), "overlay table must reference non-zero tiles")
        self.assertTrue(np.any(tiles[1:, :, :, 3] > 0), "non-zero tiles must have alpha > 0")

    def test_each_component_isolated_neutral_and_param_effect(self) -> None:
        for comp_name, (kind, channels, cfg, mutate) in COMPONENT_CASES.items():
            with self.subTest(component=comp_name):
                spec, payload = self._compile(channels, [dict(cfg)], name=f"{comp_name}.json")
                if kind == "field":
                    self.assertGreaterEqual(len(spec["fields"]), 1)
                    self.assertEqual(len(spec["overlays"]), 0)
                    for f_entry in spec["fields"]:
                        self._assert_field_active(f_entry, payload)
                else:
                    self.assertGreaterEqual(len(spec["overlays"]), 1)
                    self.assertEqual(len(spec["fields"]), 0)
                    for o_entry in spec["overlays"]:
                        self._assert_overlay_active(o_entry, payload)
                _, payload_mut = self._compile(channels, [{**cfg, **mutate}], name=f"{comp_name}_mut.json")
                self.assertNotEqual(payload, payload_mut, "parameter change must alter compiled payload")

    def test_look_single_axis_paths(self) -> None:
        cases = (
            (
                "gaze_x_only",
                {"ch_aim_x": [-1.0, 1.0]},
                {
                    "type": "look",
                    "box": [40, 36, 104, 88],
                    "gaze_x": "ch_aim_x",
                    "interior": ["orb_alpha"],
                    "allow": ["orb_alpha", "slab_core"],
                    "iris_center": [72, 62],
                    "plateau_radii": [6, 6],
                    "zero_radii": [14, 14],
                    "gaze_amp": 6.0,
                    "samples": 3,
                },
                0,
            ),
            (
                "lid_only",
                {"ch_squint": [-1.0, 1.0]},
                {
                    "type": "look",
                    "box": [40, 36, 104, 88],
                    "lid": "ch_squint",
                    "allow": ["orb_alpha", "slab_core"],
                    "samples": 3,
                    "upper_curve": [[54, 54], [72, 48], [90, 54]],
                    "lower_curve": [[54, 70], [72, 76], [90, 70]],
                },
                1,
            ),
        )
        for label, channels, cfg, active_axis in cases:
            with self.subTest(case=label):
                spec, payload = self._compile(channels, [cfg], name=f"{label}.json")
                self.assertEqual(len(spec["fields"]), 1)
                arr = self._assert_field_active(spec["fields"][0], payload)
                self.assertTrue(np.any(arr[..., active_axis] != 0))
                self.assertTrue(np.all(arr[..., 1 - active_axis] == 0))

    def test_look_lid_bounds_and_lower_alignment(self) -> None:
        _, channels, cfg, _ = COMPONENT_CASES["look"]
        rev = {"upper_curve": [[90, 54], [72, 48], [54, 54]], "lower_curve": [[90, 70], [72, 76], [54, 70]]}
        spec, payload = self._compile(
            {**channels, "ch_squint": [0.0, 0.5]},
            [{**cfg, **rev, "inner_wall": [56, -1]}],
            name="look_rev_sub.json",
        )
        self._assert_field_active(spec["fields"][0], payload)
        for label, bounds in (("lo_oob", [-1.5, 1.0]), ("hi_oob", [0.0, 1.5])):
            with self.subTest(case=label), self.assertRaisesRegex(ValueError, r"ch_squint.*\[-1, 1\]"):
                self._compile({**channels, "ch_squint": bounds}, [dict(cfg)], name=f"look_{label}.json")
        bad_align = (
            ("up_out_flipped", {"upper_curve": rev["upper_curve"]}),
            ("wall_wrong_side", {"inner_wall": [68, 1]}),
            ("rev_wall_wrong_side", {"lower_curve": rev["lower_curve"], "inner_wall": [76, -1]}),
        )
        for label, patch in bad_align:
            with self.subTest(case=label), self.assertRaisesRegex(ValueError, "opposite sides"):
                self._compile(channels, [{**cfg, **patch}], name=f"look_{label}.json")

    def test_all_components_compose_together(self) -> None:
        channels = {k: v for _, ch, _, _ in COMPONENT_CASES.values() for k, v in ch.items()}
        components = [dict(cfg) for _, _, cfg, _ in COMPONENT_CASES.values()]
        spec, payload = self._compile(channels, components, name="combined.json")
        self.assertEqual((len(spec["fields"]), len(spec["overlays"])), (5, 3))
        for f_entry in spec["fields"]:
            self._assert_field_active(f_entry, payload)
        for o_entry in spec["overlays"]:
            self._assert_overlay_active(o_entry, payload)

    def test_data_only_subset_and_rename(self) -> None:
        subset = ("pose", "cloth", "brow", "blush")
        base_ch = {k: v for name in subset for k, v in COMPONENT_CASES[name][1].items()}
        base_comps = [dict(COMPONENT_CASES[name][2]) for name in subset]
        base_spec, base_payload = self._compile(base_ch, base_comps, name="subset.json")
        self.assertEqual((len(base_spec["fields"]), len(base_spec["overlays"])), (3, 1))

        part_map = {p: (f"alt_{p}" if p else "") for p in DEFAULT_PARTS}
        ch_map = {ch: f"renamed_{ch}" for ch in base_ch}
        renamed_comps = [
            {
                k: (
                    ch_map[v]
                    if k in ("yaw", "channel", "tilt_channel")
                    else part_map[v]
                    if k in ("part", "skin")
                    else [part_map[p] for p in v]
                    if k == "parts"
                    else v
                )
                for k, v in comp.items()
            }
            for comp in base_comps
        ]
        ren_spec, ren_payload = self._compile(
            {ch_map[k]: v for k, v in base_ch.items()},
            renamed_comps,
            fixture=_make_geometric_fixture([part_map[p] for p in DEFAULT_PARTS]),
            name="renamed.json",
        )
        self.assertEqual((len(ren_spec["fields"]), len(ren_spec["overlays"])), (3, 1))
        self.assertEqual(base_payload, ren_payload)

    def test_invalid_reference_and_out_of_bounds_fail(self) -> None:
        cases = (
            ("unknown_channel", "strand", {"channel": "ch_does_not_exist"}),
            ("unknown_part", "cloth", {"parts": ["part_does_not_exist"]}),
            ("local_box_out_of_bounds", "blush", {"box": [0, 0, 40, 40]}),
            ("canvas_box_out_of_bounds", "pose", {"box": [0, 0, WIDTH + 8, HEIGHT]}),
        )
        for label, comp_name, patch in cases:
            with self.subTest(case=label):
                _, channels, cfg, _ = COMPONENT_CASES[comp_name]
                with self.assertRaises(ValueError):
                    self._compile(channels, [{**cfg, **patch}], name=f"{label}.json")

    def test_blink_protect_and_erase_paths(self) -> None:
        _, channels, base_cfg, _ = COMPONENT_CASES["blink"]
        base_spec, base_payload = self._compile(channels, [dict(base_cfg)], name="blink_base.json")
        base_frame = _overlay_frame(base_spec["overlays"][0], base_payload, -1)
        self.assertTrue(np.all(base_frame[21:24, 27:30, 3] == 255))
        self.assertTrue(np.all(base_frame[3:7, 3:7, 3] < 255))

        prot_cfg = {**base_cfg, "protect_paths": ["M 69 59 L 75 59 L 75 65 L 69 65 Z"]}
        prot_spec, prot_payload = self._compile(channels, [prot_cfg], name="blink_prot.json")
        self._assert_overlay_active(prot_spec["overlays"][0], prot_payload)
        prot_frame = _overlay_frame(prot_spec["overlays"][0], prot_payload, -1)
        self.assertTrue(np.all(prot_frame[21:24, 27:30, 3] == 0))

        erase_cfg = {**base_cfg, "erase_paths": ["M 46 42 L 52 42 L 52 48 L 46 48 Z"]}
        path = self.tmp_dir / "blink_erase.json"
        path.write_text(
            json.dumps(
                {
                    "version": 1,
                    "size": [WIDTH, HEIGHT],
                    "local": LOCAL,
                    "step": STEP,
                    "channels": channels,
                    "components": [erase_cfg],
                }
            ),
            encoding="utf-8",
        )
        _, _, _, _, _, owners_bytes, erase_spec, erase_payload = compile_recipe(
            path, self.tmp_dir, lambda _d, used_paths=None: self._fixture, []
        )
        self.assertEqual(owners_bytes, self._fixture[5])
        self._assert_overlay_active(erase_spec["overlays"][0], erase_payload)
        erase_frame = _overlay_frame(erase_spec["overlays"][0], erase_payload, -1)
        self.assertTrue(np.all(erase_frame[3:7, 3:7, 3] == 255))

    def test_blink_default_no_wings_and_invalid_paths(self) -> None:
        _, channels, base_cfg, _ = COMPONENT_CASES["blink"]
        _, default_payload = self._compile(channels, [dict(base_cfg)], name="blink_def_wings.json")
        _, empty_payload = self._compile(channels, [{**base_cfg, "wings": []}], name="blink_empty_wings.json")
        _, winged_payload = self._compile(
            channels, [{**base_cfg, "wings": [{"length": 10.0, "lift": -5.0}]}], name="blink_with_wings.json"
        )
        self.assertEqual(default_payload, empty_payload)
        self.assertNotEqual(default_payload, winged_payload)

        bad_cases = (
            ("invalid_protect_path", {"protect_paths": ["not a path"]}),
            ("invalid_erase_path", {"erase_paths": ["M 10"]}),
            ("out_of_box_protect_path", {"protect_paths": ["M 120 100 L 130 100 L 130 110 L 120 110 Z"]}),
            ("out_of_box_erase_path", {"erase_paths": ["M 120 100 L 130 100 L 130 110 L 120 110 Z"]}),
        )
        for label, patch in bad_cases:
            with self.subTest(case=label):
                with self.assertRaises(ValueError):
                    self._compile(channels, [{**base_cfg, **patch}], name=f"{label}.json")

    def test_blink_rejects_orphan_optional_params(self) -> None:
        _, channels, base_cfg, _ = COMPONENT_CASES["blink"]
        bad_cases = (
            ("joy_closed", {"joy_closed": [[56, 60], [72, 58], [88, 60]]}),
            ("joy_samples", {"joy_samples": 3}),
            ("crease_closed", {"crease_closed": [[56, 56], [72, 54], [88, 56]]}),
            ("crease_opacity", {"crease_opacity": 0.3}),
        )
        for param, patch in bad_cases:
            with self.subTest(param=param):
                with self.assertRaisesRegex(ValueError, param):
                    self._compile(channels, [{**base_cfg, **patch}], name=f"blink_orphan_{param}.json")

    def test_mouth_open_only_and_samples(self) -> None:
        _, full_ch, full_cfg, _ = COMPONENT_CASES["mouth"]
        open_ch = {"ch_jaw": full_ch["ch_jaw"]}
        open_cfg = {k: v for k, v in full_cfg.items() if k not in ("round", "smile")}

        spec, payload = self._compile(
            open_ch, [{**open_cfg, "samples": {"open": 4}}], name="mouth_open_only.json"
        )
        self.assertEqual(len(spec["overlays"]), 1)
        axes = spec["overlays"][0]["axes"]
        self.assertEqual(len(axes), 1)
        self.assertEqual(axes[0]["channel"], "ch_jaw")
        self.assertEqual(len(axes[0]["knots"]), 4)
        self._assert_overlay_active(spec["overlays"][0], payload)

        tiny_spec, tiny_payload = self._compile(
            {"ch_jaw": [0.0, 1e-7]}, [open_cfg], name="mouth_open_tiny.json"
        )
        tiny_knots = tiny_spec["overlays"][0]["axes"][0]["knots"]
        self.assertEqual(len(tiny_knots), 10)
        self.assertEqual(tiny_knots[0], 0.0)
        self.assertAlmostEqual(tiny_knots[-1], 1e-7, delta=1e-13)
        self._assert_overlay_active(tiny_spec["overlays"][0], tiny_payload)

        bad_cases = (
            ("disabled_round_samples", open_ch, {**open_cfg, "samples": {"round": 4}}),
            ("disabled_smile_samples", open_ch, {**open_cfg, "samples": {"smile": 5}}),
            ("even_smile_samples", full_ch, {**full_cfg, "samples": {"smile": 4}}),
        )
        for label, ch, cfg in bad_cases:
            with self.subTest(case=label):
                with self.assertRaises(ValueError):
                    self._compile(ch, [cfg], name=f"{label}.json")

    def test_mouth_open_and_smile_without_round(self) -> None:
        _, full_ch, full_cfg, _ = COMPONENT_CASES["mouth"]
        ch = {"ch_jaw": full_ch["ch_jaw"], "ch_arc": full_ch["ch_arc"]}
        cfg = {k: v for k, v in full_cfg.items() if k != "round"}

        spec, payload = self._compile(
            ch, [{**cfg, "samples": {"open": 3, "smile": 3}}], name="mouth_open_smile.json"
        )
        self.assertEqual(len(spec["overlays"]), 1)
        axes = spec["overlays"][0]["axes"]
        self.assertEqual([a["channel"] for a in axes], ["ch_jaw", "ch_arc"])
        self.assertEqual(axes[1]["knots"], [-1.0, 0.0, 1.0])
        self._assert_overlay_active(spec["overlays"][0], payload)

    def test_mouth_explicit_knot_samples(self) -> None:
        _, full_ch, full_cfg, _ = COMPONENT_CASES["mouth"]
        ch = {"ch_jaw": [0.0, 2.0], "ch_arc": [-2.0, 4.0]}
        cfg = {k: v for k, v in full_cfg.items() if k != "round"}

        spec, payload = self._compile(
            ch,
            [{**cfg, "samples": {"open": [0, 0.2, 1], "smile": [-1.0, -0.25, 0.0, 0.2, 1.0]}}],
            name="mouth_explicit_knots.json",
        )
        self.assertEqual(len(spec["overlays"]), 1)
        axes = spec["overlays"][0]["axes"]
        self.assertEqual([a["channel"] for a in axes], ["ch_jaw", "ch_arc"])
        np.testing.assert_allclose(axes[0]["knots"], [0.0, 0.4, 2.0], atol=1e-6)
        np.testing.assert_allclose(axes[1]["knots"], [-2.0, -0.5, 0.0, 0.8, 4.0], atol=1e-6)
        self._assert_overlay_active(spec["overlays"][0], payload)

        open_ch = {"ch_jaw": full_ch["ch_jaw"]}
        open_cfg = {k: v for k, v in full_cfg.items() if k not in ("round", "smile")}
        hi_spec, hi_payload = self._compile(
            open_ch, [{**open_cfg, "samples": {"open": 12}}], name="mouth_open_count_12.json"
        )
        self.assertEqual(len(hi_spec["overlays"][0]["axes"][0]["knots"]), 12)
        self._assert_overlay_active(hi_spec["overlays"][0], hi_payload)

        bad_cases = (
            ("smile_missing_zero", {"smile": [-1.0, -0.5, 0.5, 1.0]}),
            ("open_missing_start", {"open": [0.2, 0.5, 1.0]}),
            ("open_missing_end", {"open": [0.0, 0.2, 0.8]}),
            ("smile_missing_lo", {"smile": [-0.5, 0.0, 1.0]}),
            ("open_unsorted", {"open": [0.0, 0.6, 0.2, 1.0]}),
            ("smile_unsorted", {"smile": [-1.0, 0.2, 0.0, 1.0]}),
            ("open_duplicate", {"open": [0.0, 0.2, 0.2, 1.0]}),
            ("open_bool_elem", {"open": [0.0, True]}),
            ("open_bool_count", {"open": True}),
            ("open_too_short", {"open": [0.0]}),
            ("open_bad_type", {"open": [0.0, "0.5", 1.0]}),
        )
        for label, samples in bad_cases:
            with self.subTest(case=label):
                with self.assertRaises(ValueError):
                    self._compile(ch, [{**cfg, "samples": samples}], name=f"mouth_bad_{label}.json")

    def test_mouth_upper_lift_and_round_tongue_height(self) -> None:
        _, full_ch, full_cfg, _ = COMPONENT_CASES["mouth"]
        base_cfg = {**full_cfg, "samples": {"open": 3, "round": 3, "smile": 3}}
        base_spec, base_payload = self._compile(full_ch, [base_cfg], name="mouth_ul_base.json")
        self._assert_overlay_active(base_spec["overlays"][0], base_payload)

        _, def_ul_payload = self._compile(
            full_ch, [{**base_cfg, "upper_lift": 0.32}], name="mouth_ul_def.json"
        )
        self.assertEqual(base_payload, def_ul_payload)

        ul_spec, ul_payload = self._compile(
            full_ch, [{**base_cfg, "upper_lift": 0.12}], name="mouth_ul_low.json"
        )
        self._assert_overlay_active(ul_spec["overlays"][0], ul_payload)
        self.assertNotEqual(base_payload, ul_payload)

        rt_spec, rt_payload = self._compile(
            full_ch, [{**base_cfg, "round_tongue_height": 0.72}], name="mouth_rt_high.json"
        )
        self._assert_overlay_active(rt_spec["overlays"][0], rt_payload)
        self.assertNotEqual(base_payload, rt_payload)

        open_ch = {"ch_jaw": full_ch["ch_jaw"]}
        open_cfg = {k: v for k, v in full_cfg.items() if k not in ("round", "smile")}
        open_spec, open_payload = self._compile(
            open_ch, [{**open_cfg, "samples": {"open": 3}, "upper_lift": 0.15}], name="mouth_open_ul.json"
        )
        self._assert_overlay_active(open_spec["overlays"][0], open_payload)

        with self.assertRaisesRegex(ValueError, "round_tongue_height"):
            self._compile(open_ch, [{**open_cfg, "round_tongue_height": 0.5}], name="mouth_orphan_rt.json")
        for label, patch in (
            ("upper_lift_oob", {"upper_lift": 1.2}),
            ("round_tongue_height_oob", {"round_tongue_height": 0.05}),
        ):
            with self.subTest(case=label):
                with self.assertRaises(ValueError):
                    self._compile(full_ch, [{**base_cfg, **patch}], name=f"mouth_{label}.json")

    def test_brow_single_channel_path(self) -> None:
        _, full_ch, full_cfg, _ = COMPONENT_CASES["brow"]
        ch_only = {"ch_ridge_y": full_ch["ch_ridge_y"]}
        cfg_only = {k: v for k, v in full_cfg.items() if k != "tilt_channel"}

        spec, payload = self._compile(ch_only, [cfg_only], name="brow_single_ch.json")
        self.assertEqual(len(spec["fields"]), 1)
        axes = spec["fields"][0]["axes"]
        self.assertEqual(len(axes), 1)
        self.assertEqual(axes[0]["channel"], "ch_ridge_y")
        arr = self._assert_field_active(spec["fields"][0], payload)
        self.assertTrue(np.all(arr[..., 0] == 0))
        self.assertTrue(np.any(arr[..., 1] != 0))

        for bad_key, bad_val in (("tilt", 4.0), ("angle", 5.0)):
            with self.subTest(param=bad_key):
                with self.assertRaises(ValueError):
                    self._compile(ch_only, [{**cfg_only, bad_key: bad_val}], name=f"brow_bad_{bad_key}.json")

    def test_brow_cell_jacobian_det_four_corners(self) -> None:
        # 2x2 cell (step=4): TL=1.0 and BR=1.0 (and center=1.0) are normal,
        # while TR=3.0 is the extreme max and BL=-1.0 is the extreme min.
        dx = np.array([[0.0, 1.0], [2.0, -3.0]], dtype=np.float32)
        dy = np.array([[0.0, 2.0], [0.0, 6.0]], dtype=np.float32)
        det_min, det_max = brow._cell_jacobian_det(dx, dy, float(STEP))
        self.assertEqual(det_min.shape, (1, 1))
        self.assertEqual(det_max.shape, (1, 1))
        np.testing.assert_allclose(det_min, [[-1.0]], atol=1e-6)
        np.testing.assert_allclose(det_max, [[3.0]], atol=1e-6)

        clamped_dx, clamped_dy = brow._enforce_jacobian_bounds(
            dx, dy, np.zeros((2, 2), dtype=bool), float(STEP)
        )
        fixed_min, fixed_max = brow._cell_jacobian_det(clamped_dx, clamped_dy, float(STEP))
        self.assertGreaterEqual(float(fixed_min.min()), brow._FALLBACK_MIN_DET)
        self.assertLessEqual(float(fixed_max.max()), brow._FALLBACK_MAX_DET)
        self.assertFalse(np.array_equal(clamped_dx, dx) and np.array_equal(clamped_dy, dy))


if __name__ == "__main__":
    unittest.main()
