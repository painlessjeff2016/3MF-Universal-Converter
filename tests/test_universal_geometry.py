import unittest

from printer_profile import BedGeometry
from geometry import (
    translate_point,
    center_bbox,
    translate_bbox,
    fits_rectangular_bounds,
)


AD5X = BedGeometry((
    (0, 0),
    (220, 0),
    (220, 220),
    (0, 220),
))

AD5M = BedGeometry((
    (-110, -110),
    (110, -110),
    (110, 110),
    (-110, 110),
))

LARGE_BED = BedGeometry((
    (0, 0),
    (350, 0),
    (350, 350),
    (0, 350),
))


class TestUniversalGeometry(unittest.TestCase):

    def test_corner_to_center_origin(self):
        self.assertEqual(
            translate_point(110, 110, AD5X, AD5M),
            (0, 0),
        )

    def test_center_to_corner_origin(self):
        self.assertEqual(
            translate_point(0, 0, AD5M, AD5X),
            (110, 110),
        )

    def test_offset_preserved(self):
        self.assertEqual(
            translate_point(130, 90, AD5X, AD5M),
            (20, -20),
        )

    def test_same_printer(self):
        self.assertEqual(
            translate_point(42, 75, AD5X, AD5X),
            (42, 75),
        )

    def test_larger_bed(self):
        self.assertEqual(
            translate_point(110, 110, AD5X, LARGE_BED),
            (175, 175),
        )

    def test_center_model(self):
        bbox = (50, 50, 150, 150)
        dx, dy = center_bbox(bbox, AD5M)

        self.assertEqual(
            translate_bbox(bbox, dx, dy),
            (-50, -50, 50, 50),
        )

    def test_model_dimensions_preserved(self):
        bbox = (20, 30, 70, 100)
        moved = translate_bbox(bbox, -110, -110)

        self.assertEqual(moved[2] - moved[0], 50)
        self.assertEqual(moved[3] - moved[1], 70)

    def test_model_fits(self):
        self.assertTrue(
            fits_rectangular_bounds((-50, -50, 50, 50), AD5M)
        )

    def test_oversized_model(self):
        self.assertFalse(
            fits_rectangular_bounds((-120, -50, 120, 50), AD5M)
        )

    def test_margin(self):
        self.assertFalse(
            fits_rectangular_bounds(
                (-110, -110, 110, 110), AD5M, margin=5
            )
        )


if __name__ == "__main__":
    unittest.main()
