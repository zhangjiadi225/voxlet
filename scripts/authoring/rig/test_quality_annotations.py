"""Contract unit tests for ``quality.annotations`` and ``quality.edges``."""

from __future__ import annotations

import hashlib
import json
import re
import unittest
from typing import Any

import numpy as np

if __package__:
    from .quality.annotations import (
        MAX_LANDMARK_FINDINGS,
        MAX_LANDMARKS,
        VISIBLE_ALPHA,
        analyze_annotations,
    )
    from .quality.edges import edge_reviews
else:
    from quality.annotations import (
        MAX_LANDMARK_FINDINGS,
        MAX_LANDMARKS,
        VISIBLE_ALPHA,
        analyze_annotations,
    )
    from quality.edges import edge_reviews

ASSET_SHA = hashlib.sha256(b"voxlet-annotations-fixture").hexdigest()
OTHER_SHA = hashlib.sha256(b"voxlet-other-fixture").hexdigest()
UPPER_HEX_SHA = "0123456789ABCDEF" * 4
LIGHT, DARK, FLAT = (240, 235, 220, 255), (25, 35, 70, 255), (150, 150, 150, 255)
CODE_RE = re.compile(r"^[a-z][a-z0-9_]*(\.[a-z0-9_]+)*$")
W, H = 64, 48


def _ro(arr: np.ndarray) -> np.ndarray:
    arr.setflags(write=False)
    return arr


def _scene(*, parts=None, c_left=LIGHT, c_right=DARK, color_x=32, owner_x=32, dust=False):
    part_list = ["", "panel_a", "panel_b"] if parts is None else list(parts)
    rgba, owners = np.zeros((H, W, 4), dtype=np.uint8), np.zeros((H, W), dtype=np.uint16)
    rgba[6 : H - 6, 8:color_x], rgba[6 : H - 6, color_x : W - 8] = c_left, c_right
    owners[6 : H - 6, 8:owner_x], owners[6 : H - 6, owner_x : W - 8] = 1, 2
    if dust:
        for nx, ny, rgb in ((1, 1, (255, 0, 255)), (60, 10, (0, 255, 255)), (color_x, 5, (255, 255, 0))):
            rgba[ny, nx] = (*rgb, 0)
    spec = {
        "asset": ASSET_SHA,
        "size": [W, H],
        "local": [0, 0, W, H],
        "step": 3,
        "parts": part_list,
        "channels": {},
        "fields": [],
        "overlays": [],
        "presets": {},
        "visemes": {},
        "springs": [],
    }
    return spec, _ro(rgba), _ro(owners)


def _lm(points: list[dict[str, Any]], *, asset: str = ASSET_SHA, version: Any = 1) -> dict[str, Any]:
    return {"version": version, "asset": asset, "points": points}


class QualityAnnotationsTest(unittest.TestCase):
    def _check_findings(self, findings: Any, parts: list[str]) -> None:
        self.assertIsInstance(findings, list)
        json.dumps(findings, allow_nan=False, ensure_ascii=False)
        valid = set(parts[1:])
        for f in findings:
            self.assertIsInstance(f, dict)
            self.assertIn(f.get("severity"), ("error", "review"))
            self.assertRegex(str(f.get("code", "")), CODE_RE)
            self.assertTrue(isinstance(f.get("message"), str) and f["message"].strip())
            self.assertTrue(isinstance(f.get("hint"), str) and f["hint"].strip())
            if "part" in f:
                self.assertIn(f["part"], valid)
            if "xy" in f:
                xy = f["xy"]
                self.assertTrue(isinstance(xy, list) and len(xy) == 2 and all(type(v) is int for v in xy))
                self.assertTrue(0 <= xy[0] < W and 0 <= xy[1] < H)

    def _check_report(self, report: Any, parts: list[str]) -> dict[str, Any]:
        self.assertIsInstance(report, dict)
        json.dumps(report, allow_nan=False, ensure_ascii=False)
        self.assertEqual(report.get("parts"), len(parts) - 1)
        lm = report.get("landmarks")
        self.assertTrue(
            isinstance(lm, dict) and type(lm.get("checked")) is int and type(lm.get("matched")) is int
        )
        self.assertTrue(0 <= lm["matched"] <= lm["checked"])
        self._check_findings(report.get("findings"), parts)
        return report

    def test_edges_and_thresholds(self) -> None:
        spec, rgba, owners = _scene()
        self.assertEqual(edge_reviews(rgba, owners, spec["parts"]), [])
        rep = self._check_report(analyze_annotations(spec, rgba, owners), spec["parts"])
        self.assertEqual((rep["landmarks"], rep["findings"]), ({"checked": 0, "matched": 0}, []))
        mspec, mrgba, mown = _scene(color_x=32, owner_x=28)
        revs = edge_reviews(mrgba, mown, mspec["parts"])
        self._check_findings(revs, mspec["parts"])
        self.assertGreaterEqual(len(revs), 1)
        mrep = self._check_report(analyze_annotations(mspec, mrgba, mown), mspec["parts"])
        self.assertGreaterEqual(len(mrep["findings"]), 1)
        self.assertEqual(mrep, analyze_annotations(mspec, mrgba, mown))
        fspec, frgba, fown = _scene(c_left=FLAT, c_right=FLAT)
        for items in (
            edge_reviews(frgba, fown, fspec["parts"]),
            self._check_report(analyze_annotations(fspec, frgba, fown), fspec["parts"])["findings"],
        ):
            self._check_findings(items, fspec["parts"])
            self.assertFalse(any(f["severity"] == "error" for f in items))

    def test_narrow_abc_boundary_does_not_leak_across_owner_seam(self) -> None:
        parts = ["", "panel_a", "panel_b", "panel_c"]
        rgba = np.empty((24, 24, 4), dtype=np.uint8)
        owners = np.empty((24, 24), dtype=np.uint16)
        rgba[:, :10], owners[:, :10] = (150, 150, 150, 255), 1
        rgba[:, 10:13], owners[:, 10:13] = (165, 165, 165, 255), 2
        rgba[:, 13:], owners[:, 13:] = (25, 25, 25, 255), 3
        rgba, owners = _ro(rgba), _ro(owners)
        for label, r_var, o_var in (
            ("horiz", rgba, owners),
            ("horiz_flip", rgba[:, ::-1], owners[:, ::-1]),
            ("vert", rgba.transpose(1, 0, 2), owners.T),
            ("vert_flip", rgba.transpose(1, 0, 2)[::-1], owners.T[::-1]),
        ):
            with self.subTest(axis=label):
                self.assertEqual(edge_reviews(r_var, o_var, parts), [])

    def test_dust_and_multilingual_ids(self) -> None:
        spec, rgba, owners = _scene(dust=True)
        self.assertEqual(edge_reviews(rgba, owners, spec["parts"]), [])
        self.assertEqual(
            self._check_report(analyze_annotations(spec, rgba, owners), spec["parts"])["findings"], []
        )
        uni = ["", "区块_甲", "ブロック_乙"]
        uspec, urgba, uown = _scene(parts=uni)
        lm = _lm([{"xy": [14, 20], "part": "区块_甲"}, {"xy": [50, 12], "part": "ブロック_乙"}])
        urep = self._check_report(analyze_annotations(uspec, urgba, uown, landmarks=lm), uni)
        self.assertEqual((urep["landmarks"], urep["findings"]), ({"checked": 2, "matched": 2}, []))
        aspec, argba, aown = _scene(color_x=32, owner_x=28)
        umspec, umrgba, umown = _scene(parts=uni, color_x=32, owner_x=28)
        self.assertEqual(
            [f["severity"] for f in analyze_annotations(umspec, umrgba, umown)["findings"]],
            [f["severity"] for f in analyze_annotations(aspec, argba, aown)["findings"]],
        )

    def test_empty_fragmented_and_landmarks(self) -> None:
        eparts = ["", "panel_a", "panel_b", "слой_пустой"]
        espec, ergba, eown = _scene(parts=eparts)
        self.assertTrue(
            any(
                f.get("part") == "слой_пустой"
                for f in self._check_report(analyze_annotations(espec, ergba, eown), eparts)["findings"]
            )
        )
        fspec, frgba, frown = _scene(parts=["", "panel_a", "shattered"])
        rgba, owners = frgba.copy(), frown.copy()
        for sx, sy in ((2, 2), (2, 12), (2, 22), (2, 32), (2, 42), (60, 8), (60, 20), (60, 32)):
            rgba[sy, sx], owners[sy, sx] = DARK, 2
        self.assertTrue(
            any(
                f.get("part") == "shattered"
                for f in self._check_report(
                    analyze_annotations(fspec, _ro(rgba), _ro(owners)), fspec["parts"]
                )["findings"]
            )
        )
        spec, rgba, owners = _scene()
        upper_spec = {**spec, "asset": UPPER_HEX_SHA.lower()}
        upper_lm = _lm([{"xy": [14, 20], "part": "panel_a"}], asset=UPPER_HEX_SHA)
        upper_rep = self._check_report(
            analyze_annotations(upper_spec, rgba, owners, landmarks=upper_lm), spec["parts"]
        )
        self.assertEqual((upper_rep["landmarks"], upper_rep["findings"]), ({"checked": 1, "matched": 1}, []))
        bad_lm = _lm(
            [
                {"xy": [14, 20], "part": "panel_a"},
                {"xy": [50, 12], "part": "panel_a"},
                {"xy": [2, 2], "part": "panel_b"},
            ]
        )
        lrep = self._check_report(analyze_annotations(spec, rgba, owners, landmarks=bad_lm), spec["parts"])
        self.assertEqual(lrep["landmarks"], {"checked": 3, "matched": 1})
        self.assertTrue(any(f["severity"] == "error" for f in lrep["findings"]))

    def test_invalid_inputs_raise_value_error(self) -> None:
        spec, rgba, owners = _scene()
        for bad_lm in (
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset=OTHER_SHA),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset=OTHER_SHA.upper()),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset=""),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset=None),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset=ASSET_SHA[:-1]),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset=ASSET_SHA + "0"),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset="g" + ASSET_SHA[1:]),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset=ASSET_SHA + "\n"),
            _lm([{"xy": [14, 20], "part": "panel_a"}], asset="０" + ASSET_SHA[1:]),
            _lm([{"xy": [14, 20], "part": "unknown"}]),
            _lm([{"xy": [14, 20], "part": ""}]),
            _lm([{"xy": [14, 20], "part": "panel_a"}, {"xy": [14, 20], "part": "panel_b"}]),
            _lm([{"xy": [-1, 20], "part": "panel_a"}]),
            _lm([{"xy": [W, 20], "part": "panel_a"}]),
            _lm([{"xy": [14, H], "part": "panel_a"}]),
            _lm([{"xy": [True, 20], "part": "panel_a"}]),
            _lm([{"xy": [14.5, 20], "part": "panel_a"}]),
            _lm([{"xy": [14, 20], "part": "panel_a"}], version=2),
            {"version": 1, "asset": ASSET_SHA, "points": [], "extra": 1},
            [],
        ):
            with self.assertRaises(ValueError):
                analyze_annotations(spec, rgba, owners, landmarks=bad_lm)
        oob_own = owners.copy()
        oob_own[20, 14] = len(spec["parts"])
        bad_rgb = _ro(np.zeros((H, W, 3), dtype=np.uint8))
        for s, r, o in (
            ([], rgba, owners),
            ({**spec, "size": [W + 2, H]}, rgba, owners),
            ({**spec, "parts": ["bg", "panel_a"]}, rgba, owners),
            ({**spec, "parts": ["", "a", "a"]}, rgba, owners),
            (spec, bad_rgb, owners),
            (spec, rgba, _ro(np.zeros((H, W - 1), dtype=np.uint16))),
            (spec, rgba, _ro(oob_own)),
        ):
            with self.assertRaises(ValueError):
                analyze_annotations(s, r, o)
        for r, o in ((bad_rgb, owners), (rgba, _ro(oob_own))):
            with self.assertRaises(ValueError):
                edge_reviews(r, o, spec["parts"])

    def test_low_alpha_part_review_and_alpha_ownership_invariants(self) -> None:
        parts = ["", "panel_a", "panel_b", "zone_soft"]
        spec, rgba, owners = _scene(parts=parts)
        rgba_m, own_m = rgba.copy(), owners.copy()
        rgba_m[2:4, 2:5] = (120, 140, 160, 9)
        own_m[2:4, 2:5] = 3
        rep = self._check_report(analyze_annotations(spec, _ro(rgba_m), _ro(own_m)), parts)
        self.assertEqual(rep["summary"]["errors"], 0)
        self.assertEqual(rep["summary"]["empty_parts"], 0)
        self.assertEqual(rep["summary"]["low_alpha_parts"], 1)
        low_findings = [f for f in rep["findings"] if f["code"] == "part.low_alpha_only"]
        self.assertEqual(len(low_findings), 1)
        lf = low_findings[0]
        self.assertEqual(lf["severity"], "review")
        self.assertEqual(lf["part"], "zone_soft")
        self.assertEqual(lf["max_alpha"], 9)
        self.assertEqual(lf["visible_alpha_threshold"], VISIBLE_ALPHA)
        self.assertEqual(lf["pixels"], 6)
        stat = next(s for s in rep["part_stats"] if s["part"] == "zone_soft")
        self.assertEqual((stat["pixels"], stat["visible_pixels"], stat["max_alpha"]), (6, 0, 9))

        eparts = ["", "panel_a", "panel_b", "zero_px", "zero_alpha"]
        espec, ergba, eown = _scene(parts=eparts)
        ergba_m, eown_m = ergba.copy(), eown.copy()
        eown_m[2:4, 2:4] = 4
        ergba_m[1, 1] = (90, 90, 90, 5)
        erep = self._check_report(analyze_annotations(espec, _ro(ergba_m), _ro(eown_m)), eparts)
        codes = {(f["code"], f["severity"], f.get("part")) for f in erep["findings"]}
        self.assertIn(("part.empty", "error", "zero_px"), codes)
        self.assertIn(("part.transparent_only", "error", "zero_alpha"), codes)
        self.assertIn(("alpha.owned_transparent", "error", "zero_alpha"), codes)
        self.assertIn(("alpha.unowned_low_alpha", "error", None), codes)
        self.assertEqual(erep["summary"]["empty_parts"], 2)
        self.assertEqual(erep["summary"]["low_alpha_parts"], 0)

    def test_fragment_area_and_count_thresholds(self) -> None:
        spec, rgba, owners = _scene()
        single_rgba, single_own = rgba.copy(), owners.copy()
        single_rgba[2, 2], single_own[2, 2] = DARK, 2
        srep = self._check_report(analyze_annotations(spec, _ro(single_rgba), _ro(single_own)), spec["parts"])
        self.assertEqual(srep["summary"]["fragmented_parts"], 0)
        self.assertFalse(any(f["code"] == "part.detached_fragments" for f in srep["findings"]))
        sstat = next(s for s in srep["part_stats"] if s["part"] == "panel_b")
        self.assertEqual(sstat["components"], 2)

        block_rgba, block_own = rgba.copy(), owners.copy()
        block_rgba[2:4, 2:4], block_own[2:4, 2:4] = DARK, 2
        brep = self._check_report(analyze_annotations(spec, _ro(block_rgba), _ro(block_own)), spec["parts"])
        self.assertEqual(brep["summary"]["fragmented_parts"], 1)
        bf = next(f for f in brep["findings"] if f["code"] == "part.detached_fragments")
        self.assertEqual(
            (bf["severity"], bf["part"], bf["largest_fragment_pixels"]), ("review", "panel_b", 4)
        )

        multi_rgba, multi_own = rgba.copy(), owners.copy()
        for sx, sy in ((2, 2), (2, 10), (2, 18)):
            multi_rgba[sy, sx], multi_own[sy, sx] = DARK, 2
        mrep = self._check_report(analyze_annotations(spec, _ro(multi_rgba), _ro(multi_own)), spec["parts"])
        self.assertEqual(mrep["summary"]["fragmented_parts"], 1)
        mf = next(f for f in mrep["findings"] if f["code"] == "part.detached_fragments")
        self.assertEqual((mf["severity"], mf["detached_fragments"]), ("review", 3))

    def test_landmark_cap_and_mismatch_sample_limit(self) -> None:
        spec, rgba, owners = _scene()
        total_bad = MAX_LANDMARK_FINDINGS + 5
        bad_pts = [{"xy": [32 + (i % 16), 8 + (i // 16)], "part": "panel_a"} for i in range(total_bad)]
        rep = self._check_report(
            analyze_annotations(spec, rgba, owners, landmarks=_lm(bad_pts)), spec["parts"]
        )
        self.assertEqual(rep["landmarks"], {"checked": total_bad, "matched": 0})
        mismatches = [f for f in rep["findings"] if f["code"] == "landmark.owner_mismatch"]
        summaries = [f for f in rep["findings"] if f["code"] == "landmark.owner_mismatch_summary"]
        self.assertEqual(len(mismatches), MAX_LANDMARK_FINDINGS)
        self.assertEqual(len(summaries), 1)
        self.assertEqual(summaries[0]["total_mismatches"], total_bad)
        self.assertEqual(summaries[0]["shown"], MAX_LANDMARK_FINDINGS)

        too_many = [{"xy": [i % W, (i // W) % H], "part": "panel_a"} for i in range(MAX_LANDMARKS + 1)]
        with self.assertRaises(ValueError):
            analyze_annotations(spec, rgba, owners, landmarks=_lm(too_many))


if __name__ == "__main__":
    unittest.main()
