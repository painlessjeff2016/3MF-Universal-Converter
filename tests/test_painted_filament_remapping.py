import unittest

from bambu2ad5x import paint_states, remap_paint_code, remap_model_paint


class PaintedFilamentRemappingTests(unittest.TestCase):
    def test_led_slot_nine_to_three(self):
        self.assertEqual(remap_paint_code(b"6C", {1: 1, 3: 2, 9: 3}), b"0C")

    def test_split_tree_and_unpainted_leaf(self):
        # Root split into two leaves: state 9 and unpainted.
        old = b"06C1"
        new = remap_paint_code(old, {9: 2})
        self.assertEqual(new, b"081")
        self.assertEqual(paint_states(new), (0, 2))

    def test_only_colour_attributes(self):
        old = b'<triangle paint_color="6C" paint_supports="6C" paint_seam="6C"/>'
        expected = b'<triangle paint_color="0C" paint_supports="6C" paint_seam="6C"/>'
        self.assertEqual(remap_model_paint(old, [1, 3, 9]), expected)

    def test_legacy_attribute(self):
        self.assertEqual(remap_model_paint(b'<triangle slic3rpe:mmu_segmentation="6C"/>', [1, 3, 9]),
                         b'<triangle slic3rpe:mmu_segmentation="0C"/>')

    def test_truncated_code(self):
        with self.assertRaises(ValueError):
            remap_paint_code(b"C", {9: 3})
