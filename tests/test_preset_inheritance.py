import unittest

from settings_policy import merge_settings
from preset_inheritance import rebuild_inheritance


class TestPresetInheritance(unittest.TestCase):

    def setUp(self):
        self.source = {
            "layer_height": "0.08",
            "sparse_infill_density": "100%",
            "machine_start_gcode": "UNTRUSTED",
        }

        self.target = {
            "layer_height": "0.2",
            "sparse_infill_density": "15%",
            "printer_settings_id": "Target printer",
            "print_settings_id": "Target process",
            "filament_settings_id": ["Target PLA"],
            "machine_start_gcode": "START_PRINT",
            "retraction_length": ["0.8"],
            "pressure_advance": ["0.025"],
            "different_settings_to_system": ["", "", ""],
            "inherits_group": ["", "Generic PLA", "Target"],
        }

        self.settings, self.report = merge_settings(
            self.source, self.target
        )

        self.result = rebuild_inheritance(
            self.settings, self.target, self.report
        )

    def test_author_overrides(self):
        process = self.result[
            "different_settings_to_system"
        ][0].split(";")

        self.assertIn("layer_height", process)
        self.assertIn("sparse_infill_density", process)

    def test_machine_overrides(self):
        machine = self.result[
            "different_settings_to_system"
        ][2].split(";")

        self.assertIn("machine_start_gcode", machine)
        self.assertIn("retraction_length", machine)

    def test_filament_overrides(self):
        filament = self.result[
            "different_settings_to_system"
        ][1].split(";")

        self.assertIn("pressure_advance", filament)

    def test_trusted_macro(self):
        self.assertEqual(
            self.result["machine_start_gcode"],
            "START_PRINT"
        )

    def test_target_inheritance(self):
        self.assertEqual(
            self.result["inherits_group"],
            self.target["inherits_group"]
        )

    def test_author_values_preserved(self):
        self.assertEqual(
            self.result["layer_height"], "0.08"
        )

        self.assertEqual(
            self.result["sparse_infill_density"], "100%"
        )

    def test_reject_invalid_override_structure(self):
        target = dict(self.target)
        target["different_settings_to_system"] = []

        with self.assertRaises(ValueError):
            rebuild_inheritance(
                self.settings, target, self.report
            )


if __name__ == "__main__":
    unittest.main()
