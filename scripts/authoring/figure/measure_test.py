"""Regression checks on measurement tensors, without downloading models."""
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "skills/voxlet-craft/scripts/figure/vision"))
from measure import chin_stroke, joined_base, measure, crown_support
from footprint import stance_axis, closed_pair, staggered_pair
from features import masked_pair
from worker import inspect
from weights import verify


class Measurements(unittest.TestCase):
    def test_inputs_and_model_cache_are_content_bound(self):
        with TemporaryDirectory() as cache:
            cache = Path(cache)
            with self.assertRaisesRegex(ValueError, "Missing or mismatched"):
                verify(cache)
            source = cache / "face.onnx"
            source.write_bytes(b"not a model")
            with self.assertRaisesRegex(ValueError, "Missing or mismatched"):
                verify(cache)
            with self.assertRaisesRegex(ValueError, "Source changed"):
                inspect(None, dict(path=str(source), sample_digest="stale"))

    def test_antialiasing_can_connect_strong_crown_ink_but_not_a_floating_sparkle(self):
        alpha = np.zeros((130, 60), np.uint8)
        mask = np.zeros_like(alpha, bool)
        mask[15:115, 10:50] = True
        alpha[mask] = 255
        bounds = (10, 15, 40, 100)
        alpha[13, 30] = 255
        self.assertEqual(crown_support(alpha, bounds, mask), 15)
        alpha[14, 30] = 110
        self.assertEqual(crown_support(alpha, bounds, mask), 13)
        alpha[13, 30] = 109
        self.assertEqual(crown_support(alpha, bounds, mask), 15)

    def test_foot_axis_needs_bilateral_support_near_the_gaze(self):
        alpha = np.zeros((224, 200), bool)
        alpha[20:220, 72:89] = True
        alpha[20:220, 111:128] = True
        bounds = (72, 20, 56, 200)
        self.assertEqual(stance_axis(alpha, bounds, 80), 99.5)
        self.assertIsNone(stance_axis(alpha, bounds, 20))

    def test_staggered_shoes_need_two_matching_attached_supports(self):
        mask = np.zeros((210, 200), bool)
        rgb = np.zeros((210, 200, 3), np.uint8)
        mask[160:200, 60:93] = mask[160:190, 104:140] = True
        check = lambda: staggered_pair(mask, rgb, (50, 0, 100, 200), 100)
        self.assertEqual(check()['centers'], [[76, 199], [121.5, 189]])
        rgb[:, 104:] = 100
        self.assertIsNone(check())
        rgb[:] = 0
        mask[175:190, 155:160] = True
        self.assertIsNone(check())
        mask[:, 155:] = False
        mask[:175, 104:140] = False
        self.assertIsNone(check())

    def test_closed_ankles_need_a_leg_separator_or_terminal_valley(self):
        mask = np.zeros((220, 200), bool)
        mask[10:210, 86:114] = True
        mask[201:210, 72:128] = True
        rgb = np.full((*mask.shape, 3), 215, np.uint8)
        infer = lambda: closed_pair(mask, rgb, (72, 10, 56, 200), 100)
        self.assertIsNone(infer())
        rgb[174:196, 99:101] = 21
        self.assertEqual(infer()["source"], "ankle_flare")
        rgb[:] = 215
        mask[205:210, 96:104] = False
        self.assertEqual(infer()["source"], "twin_tips")
        mask[203:210, 104:] = False
        self.assertIsNone(infer())

    def footprint(self, parallel=False):
        # Source colors are deliberately bright. The two painted bands
        # should be distinguishable from a flat border, regardless of hue.
        rgb = np.zeros((220, 144, 3), np.uint8)
        mask = np.zeros(rgb.shape[:2], bool)
        mask[10:210, 22:122] = True
        rgb[mask] = [255, 255, 255]
        paint = [230, 105, 62]
        rgb[202:210, 22:122] = paint
        for n in range(12):
            r = 22 if parallel else 11+n
            for x in (48, 96):
                rgb[190+n, x-r:x+r] = paint
        return mask, rgb, (22, 10, 100, 200), 72

    def test_colored_joined_sole_keeps_canvas_coordinates(self):
        found = joined_base(*self.footprint())
        self.assertEqual(found["source"], "joined_sole")
        self.assertEqual(found["centers"], [[47.5, 209], [95.5, 209]])
        self.assertEqual(found["separation_y"], 190)

    def test_parallel_border_and_broken_or_offset_base_do_not_vote(self):
        self.assertIsNone(joined_base(*self.footprint(parallel=True)))
        mask, rgb, bounds, center = self.footprint()
        self.assertIsNone(joined_base(mask, rgb, bounds, center+18))
        rgb[202:210, 66:78] = 255
        self.assertIsNone(joined_base(mask, rgb, bounds, center))

    def test_weak_jaw_estimate_uses_a_broad_stroke_only(self):
        img = np.full((110, 160, 3), 208, np.uint8)
        pair = np.array([[40., 35.], [120., 35.]])
        jaw = [80., 76.]
        obs = {"edge_y": 76, "heatmap_count": 0}
        img[80:83, 79:82] = 36
        self.assertEqual(chin_stroke(img, pair, jaw, obs), jaw)
        img[80:83, 60:100] = 36
        self.assertEqual(chin_stroke(img, pair, jaw, obs), [80., 81.])
        self.assertEqual(chin_stroke(img, pair, jaw, {**obs, "heatmap_count": 2}), jaw)
        self.assertIsNone(chin_stroke(img, None, None, {}))

    def measure_pupils(self, confidence, offset):
        mask, rgb, _, _ = self.footprint()
        rgba = np.dstack((rgb, mask.astype(np.uint8)*255))
        features = Mock()
        pair = np.array([[54., 42.], [90., 42.]])
        marks = {"heatmap_pair": pair.tolist(), "spots": (pair + [0, offset]).tolist()}
        features.run.return_value = ([72, 44, 85, 72, confidence], False, None)
        with patch('measure.read', return_value=(rgba, [])), \
                patch('measure.eyes', return_value=(pair, "pupils", marks)), \
                patch('measure.chin', return_value=([72., 90.], {"edge_strength": .9,
                                                                 "heatmap_count": 0, "edge_y": 90})):
            return measure(features, None)

    def test_fallback_box_is_not_a_detection_even_with_agreeing_marks(self):
        result = self.measure_pupils(0., 0)
        self.assertIn("weak_face_evidence", result["reasons"])
        self.assertIsNone(result["detail"])

    def test_weak_box_needs_corroborating_eyes(self):
        self.assertIn("weak_face_evidence", self.measure_pupils(.12, 10)["reasons"])
        self.assertNotIn("weak_face_evidence", self.measure_pupils(.12, 1)["reasons"])

    def test_only_corroborated_unambiguous_clip_pairs_override_contrast(self):
        def layer(part, x, width, mask=None):
            return dict(part=part, mask=mask, mask_only=False, bounds=[x, 40, x+width, 80])
        layers = [layer("a", 20, 50), layer("b", 120, 50), layer("c", 15, 45, "a"),
                  layer("d", 32, 14, "a"), layer("e", 130, 45, "b")]
        votes = np.array([[42., 68.], [147., 68.]])
        ink = (.3, votes - [0, 14])
        np.testing.assert_equal(masked_pair(layers, votes, ink), [[39.5, 59.5], [149.5, 59.5]])
        self.assertIsNone(masked_pair(layers[:-1], votes, ink))
        self.assertIsNone(masked_pair(layers, votes, (.3, votes + [0, 35])))
        duplicate = [layer("f", 20, 50), layer("g", 15, 45, "f")]
        self.assertIsNone(masked_pair(layers+duplicate, votes, ink))


if __name__ == "__main__":
    unittest.main()
