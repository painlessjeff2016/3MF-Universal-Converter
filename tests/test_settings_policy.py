import unittest
from copy import deepcopy

from settings_policy import (
    classify,
    adapt_shape,
    merge_settings,
)


class TestSettingsPolicy(unittest.TestCase):

    def test_machine_settings(self):
        self.assertEqual(
            classify("machine_start_gcode"), "trusted"
        )
        self.assertEqual(
            classify("printable_area"), "machine"
        )
        self.assertEqual(
            classify("retraction_length"), "machine"
        )

    def test_author_settings(self):
        for key in (
            "layer_height",
            "sparse_infill_density",
            "wall_loops",
            "enable_support",
        ):
            self.assertEqual(classify(key), "process")

    def test_filament_calibration(self):
        self.assertEqual(
            classify("pressure_advance"), "filament"
        )

    def test_motion_settings(self):
        self.assertEqual(
            classify("outer_wall_speed"), "motion"
        )

    def test_multimaterial_deferred(self):
        self.assertEqual(
            classify("enable_prime_tower"), "multimaterial"
        )

    def test_scalar_to_list(self):
        self.assertEqual(
            adapt_shape("50", ["100"]), ["50"]
        )

    def test_list_to_scalar(self):
        self.assertEqual(
            adapt_shape(["50"], "100"), "50"
        )

    def test_reject_vector_loss(self):
        with self.assertRaises(ValueError):
            adapt_shape(["50", "100"], "50")

    def test_hueforge_preservation(self):
        source = {
            "layer_height": "0.08",
            "initial_layer_print_height": "0.16",
            "sparse_infill_density": "100%",
            "enable_support": "0",
            "machine_start_gcode": "UNTRUSTED",
            "post_process": ["/untrusted/script"],
        }

        target = {
            "layer_height": "0.2",
            "initial_layer_print_height": "0.3",
            "sparse_infill_density": "15%",
            "enable_support": "1",
            "machine_start_gcode": "START_PRINT",
            "post_process": [],
        }

        result, report = merge_settings(source, target)

        self.assertEqual(result["layer_height"], "0.08")
        self.assertEqual(
            result["initial_layer_print_height"], "0.16"
        )
        self.assertEqual(
            result["sparse_infill_density"], "100%"
        )
        self.assertEqual(result["enable_support"], "0")
        self.assertEqual(
            result["machine_start_gcode"], "START_PRINT"
        )
        self.assertEqual(result["post_process"], [])

    def test_inputs_unchanged(self):
        source = {"layer_height": "0.08"}
        target = {"layer_height": "0.2"}
        original = deepcopy(target)

        merge_settings(source, target)

        self.assertEqual(target, original)

    def test_fuzzy_skin_schema(self):
        result, _ = merge_settings(
            {"fuzzy_skin": "none"},
            {"fuzzy_skin": "disabled_fuzzy"},
        )
        self.assertEqual(
            result["fuzzy_skin"], "disabled_fuzzy"
        )


if __name__ == "__main__":
    unittest.main()
