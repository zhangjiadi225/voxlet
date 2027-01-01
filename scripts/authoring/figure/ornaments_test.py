"""Geometric cues on numeric tensors without external artwork or model weights."""
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "skills/voxlet-craft/scripts/figure/vision"))
from ornaments import ornaments
from ties import ties
from detail import carried_lines


class OrnamentCues(unittest.TestCase):
    def test_color_edges_count_even_at_equal_luminance(self):
        y, x = np.indices((300, 280))
        data = np.full((300, 280, 4), (0, 100, 0, 255), dtype=np.uint8)
        # Luminance differs by less than one digital level, but the channel
        # gradients of a circular fastener and an elongated strip are real.
        inside = (x - 90) ** 2 + (y - 175) ** 2 <= 11 ** 2
        data[inside | ((x >= 142) & (x < 162) & (y >= 105) & (y < 185))] = [196, 0, 0, 255]
        fields = ornaments(data, 120, 285, 274)
        self.assertEqual(len(fields), 2)
        dot = next(f for f in fields if not f['long'])
        self.assertAlmostEqual(dot['center'][0], 90, delta=1)
        self.assertAlmostEqual(dot['center'][1], 175, delta=1)
        bar = next(f for f in fields if f['long'])
        self.assertGreater(bar['size'][0], 75)
        data[:, :, 3] = 0
        self.assertEqual(ornaments(data, 120, 285, 274), [])

    def test_short_or_uninformative_bands_have_no_semantic_guess(self):
        raw = np.zeros((128, 64, 4), dtype=np.uint8)
        self.assertEqual(ornaments(raw, 42, 104, 85), [])
        self.assertEqual(ornaments(raw, 110, 120, 18), [])

    def test_paired_regions_preserve_a_small_tilt_but_not_across_a_gap(self):
        fields = [dict(center=[x,y], size=[10,9], long=False, confidence=.91)
                  for x,y in [(40,108),(90,111)]]
        data = np.full((190,150,3),80,dtype=np.uint8)
        alpha = np.ones(data.shape[:2])
        group = lambda: ties(fields, [], data, alpha, 0, 1, 78, 185, 180)
        self.assertEqual(group(), [dict(kind="pair",points=[[40,108],[90,111]])])
        data[109:114,87:95] = 160
        self.assertEqual(group(), [])
        data[:] = 80
        alpha[:,59:71] = 0
        self.assertEqual(group(), [])

    def test_long_contours_must_cross_the_cut_and_have_nearby_support(self):
        pixels = np.full((320,300,4), 255, dtype=np.uint8)
        pixels[65:235,42:56,:3] = 5
        body = [[[170,154],[170,205]],[[170,216],[170,277]]]
        def trace():
            return carried_lines(pixels,145,306,288,body)
        levels = trace()
        self.assertGreaterEqual(len(levels),3)
        self.assertIn([[170,154],[170,277]],levels)
        pixels[210,:,3]=0
        self.assertNotIn([[170,154],[170,277]],trace())
        pixels[:145] = 255
        self.assertEqual(trace(), [])
        pixels[:] = 255
        pixels[65:235,:48,:3] = 5
        self.assertEqual(trace(), [])
