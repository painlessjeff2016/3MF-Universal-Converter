import unittest
from layer_changes import validate_layer_changes
from test_hueforge import LAYER_CHANGES


class TestUniversalHueForge(unittest.TestCase):
    def test_five_colour_sequence(self):
        self.assertEqual(
            validate_layer_changes(LAYER_CHANGES, 5, {1: ["1"]}),
            [(1, 1.12, 2), (1, 1.60, 3), (1, 2.00, 4), (1, 2.56, 5)],
        )

    def test_out_of_range_slot(self):
        with self.assertRaises(ValueError):
            validate_layer_changes(LAYER_CHANGES, 4, {1: ["1"]})

    def test_unknown_plate(self):
        with self.assertRaises(ValueError):
            validate_layer_changes(LAYER_CHANGES, 5, {2: ["1"]})

    def test_reject_raw_command(self):
        data = LAYER_CHANGES.replace(b'gcode="tool_change"', b'gcode="G28"')
        with self.assertRaises(ValueError):
            validate_layer_changes(data, 5, {1: ["1"]})

    def test_reject_executable_extra(self):
        data = LAYER_CHANGES.replace(b'gcode="tool_change"', b'gcode="tool_change" extra="G28"')
        with self.assertRaises(ValueError):
            validate_layer_changes(data, 5, {1: ["1"]})

    def test_reject_non_increasing_heights(self):
        data = LAYER_CHANGES.replace(b'top_z="1.60"', b'top_z="1.00"')
        with self.assertRaises(ValueError):
            validate_layer_changes(data, 5, {1: ["1"]})


if __name__ == "__main__":
    unittest.main()
