"""Contract unit tests for ``quality.visual``."""

from __future__ import annotations

import copy
import unittest

import numpy as np

if __package__:
    from .quality.visual import diagnostic_image
else:
    from quality.visual import diagnostic_image


def _ro(arr: np.ndarray) -> np.ndarray:
    arr.setflags(write=False)
    return arr


def _blank(h: int, w: int, gray: int = 200) -> tuple[np.ndarray, np.ndarray]:
    rgba = np.full((h, w, 4), (gray, gray, gray, 255), dtype=np.uint8)
    owners = np.ones((h, w), dtype=np.uint16)
    return rgba, owners


class QualityVisualTest(unittest.TestCase):
    def test_narrow_canvases_and_immutability(self) -> None:
        findings = [{"severity": "error", "xy": [0, 0]}, {"severity": "review"}]
        snap = copy.deepcopy(findings)
        for h, w in ((1, 16), (16, 1), (1, 1)):
            rgba, owners = _blank(h, w)
            img = diagnostic_image(_ro(rgba), _ro(owners), findings)
            self.assertEqual((img.mode, img.size), ("RGB", (w, h)))
        self.assertEqual(findings, snap)

    def test_tile_seam_matches_in_tile_edges(self) -> None:
        rgba, owners = _blank(520, 520, gray=180)
        owners[100:512, 100:512] = 2
        arr = np.asarray(diagnostic_image(_ro(rgba), _ro(owners), []))
        interior = arr[200, 200]
        self.assertTrue(np.array_equal(arr[200, 511], arr[200, 99]))
        self.assertTrue(np.array_equal(arr[511, 200], arr[99, 200]))
        self.assertFalse(np.array_equal(arr[200, 511], interior))
        self.assertFalse(np.array_equal(arr[511, 200], interior))

    def test_oversized_proportional_scaling(self) -> None:
        wide_rgba, wide_own = _blank(40, 4096)
        wide_img = diagnostic_image(_ro(wide_rgba), _ro(wide_own), [{"severity": "error", "xy": [4095, 20]}])
        self.assertEqual(wide_img.size, (2048, 20))
        tall_rgba, tall_own = _blank(4096, 1)
        self.assertEqual(diagnostic_image(_ro(tall_rgba), _ro(tall_own), []).size, (1, 2048))

    def test_locatable_red_blue_markers_and_json_index(self) -> None:
        rgba, owners = _blank(80, 128)
        base = np.asarray(diagnostic_image(_ro(rgba), _ro(owners), []))
        findings = [
            {"severity": "review"},
            {"severity": "error", "xy": [28, 40]},
            {"severity": "review", "xy": [96, 40]},
        ]
        marked = np.asarray(diagnostic_image(_ro(rgba), _ro(owners), findings))
        err_patch = marked[24:56, 12:44].astype(np.int16)
        rev_patch = marked[24:56, 80:112].astype(np.int16)
        self.assertTrue(
            np.any(
                (err_patch[..., 0] - err_patch[..., 1] > 80) & (err_patch[..., 0] - err_patch[..., 2] > 80)
            )
        )
        self.assertTrue(
            np.any(
                (rev_patch[..., 2] - rev_patch[..., 0] > 80) & (rev_patch[..., 2] - rev_patch[..., 1] > 40)
            )
        )
        self.assertFalse(np.any(base[..., 0].astype(np.int16) - base[..., 2].astype(np.int16) > 80))

        idx1 = np.asarray(diagnostic_image(_ro(rgba), _ro(owners), [{"severity": "error", "xy": [28, 40]}]))
        idx2_rev = np.asarray(
            diagnostic_image(
                _ro(rgba), _ro(owners), [{"severity": "review"}, {"severity": "error", "xy": [28, 40]}]
            )
        )
        idx2_err = np.asarray(
            diagnostic_image(
                _ro(rgba), _ro(owners), [{"severity": "error"}, {"severity": "error", "xy": [28, 40]}]
            )
        )
        self.assertFalse(np.array_equal(idx1, idx2_rev))
        self.assertTrue(np.array_equal(idx2_rev, idx2_err))

    def test_dense_overlapping_and_unpositioned_findings(self) -> None:
        rgba, owners = _blank(96, 96)
        findings = [{"severity": "review"} for _ in range(10)] + [
            {"severity": "error" if i % 2 == 0 else "review", "xy": [48 + (i % 3), 48 + (i % 2)]}
            for i in range(270)
        ]
        img = diagnostic_image(_ro(rgba), _ro(owners), findings)
        self.assertEqual((img.mode, img.size), ("RGB", (96, 96)))


if __name__ == "__main__":
    unittest.main()
