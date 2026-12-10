import unittest
from settings_policy import merge_settings, expand_palette
from preset_inheritance import rebuild_inheritance


class TestUniversalPalette(unittest.TestCase):
    def test_three_colours_one_reference(self):
        source = {
            "filament_colour": ["#AA0000", "#000000", "#FFFFFF"],
            "filament_type": ["PLA"] * 3,
            "filament_settings_id": ["Foreign"] * 3,
            "wall_filament": "3",
            "machine_start_gcode": "FOREIGN",
        }
        target = {
            "filament_colour": ["#00AA00"],
            "filament_type": ["PLA"],
            "filament_settings_id": ["Reference PLA"],
            "nozzle_temperature": ["220"],
            "pressure_advance": ["0.025"],
            "filament_map": ["1"],
            "wall_filament": "1",
            "machine_start_gcode": "START_PRINT",
            "different_settings_to_system": ["", "", ""],
            "inherits_group": ["Process", "PLA parent", "Machine"],
            "flush_volumes_matrix": ["0"],
        }
        merged, report = merge_settings(source, target)
        expanded = expand_palette(merged, source, target, report)
        result = rebuild_inheritance(expanded, target, report)
        self.assertEqual(result["filament_colour"], source["filament_colour"])
        self.assertEqual(result["nozzle_temperature"], ["220"] * 3)
        self.assertEqual(result["pressure_advance"], ["0.025"] * 3)
        self.assertEqual(result["filament_settings_id"], ["Reference PLA"] * 3)
        self.assertEqual(result["inherits_group"], ["Process"] + ["PLA parent"] * 3 + ["Machine"])
        self.assertEqual(len(result["different_settings_to_system"]), 5)
        self.assertEqual(result["wall_filament"], "3")
        self.assertEqual(result["machine_start_gcode"], "START_PRINT")
        self.assertEqual(result["filament_map"], ["1"] * 3)
        self.assertEqual(len(result["flush_volumes_matrix"]), 9)
        self.assertEqual(target["filament_colour"], ["#00AA00"])


if __name__ == "__main__":
    unittest.main()
