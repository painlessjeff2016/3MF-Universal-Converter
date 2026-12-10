import unittest
from types import SimpleNamespace

from settings_policy import merge_settings, expand_palette, palette_mapping
from preset_inheritance import rebuild_inheritance
from filament_capabilities import detect_capabilities


class TestMultiReference(unittest.TestCase):
    def setUp(self):
        self.source = {
            "filament_colour": ["#FF0000", "#000000", "#FFFFFF", "#FFFF00"],
            "filament_type": ["PLA"] * 4,
            "post_process": ["untrusted"],
        }
        self.target = {
            "filament_colour": ["#FFFFFF", "#000000"],
            "filament_type": ["PLA", "PLA"],
            "filament_settings_id": ["White PLA", "Black PLA"],
            "nozzle_temperature": ["220", "215"],
            "pressure_advance": ["0.025", "0.030"],
            "flush_volumes_vector": ["10", "20", "30", "40"],
            "different_settings_to_system": ["", "white_override", "black_override", ""],
            "inherits_group": ["Process", "White parent", "Black parent", "Printer"],
            "post_process": ["trusted"],
        }

    def test_palette_and_inheritance(self):
        mapping = palette_mapping(self.source, self.target)
        self.assertEqual(mapping, [0, 1, 0, 0])
        settings, report = merge_settings(self.source, self.target)
        settings = expand_palette(settings, self.source, self.target, report, mapping)
        result = rebuild_inheritance(settings, self.target, report, mapping)
        self.assertEqual(result["filament_colour"], self.source["filament_colour"])
        self.assertEqual(result["nozzle_temperature"], ["220", "215", "220", "220"])
        self.assertEqual(result["pressure_advance"], ["0.025", "0.030", "0.025", "0.025"])
        self.assertEqual(result["filament_settings_id"], ["White PLA", "Black PLA", "White PLA", "White PLA"])
        self.assertEqual(result["inherits_group"], ["Process", "White parent", "Black parent", "White parent", "White parent", "Printer"])
        self.assertEqual(len(result["different_settings_to_system"]), 6)
        self.assertIn("black_override", result["different_settings_to_system"][2])
        self.assertEqual(result["flush_volumes_vector"], ["10", "20", "30", "40", "10", "20", "10", "20"])
        self.assertEqual(result["post_process"], ["trusted"])

    def test_missing_material_rejected(self):
        self.source["filament_type"][0] = "PETG"
        with self.assertRaises(ValueError):
            palette_mapping(self.source, self.target)

    def test_conflicting_switching_flags(self):
        profile = SimpleNamespace(nozzle_diameters=[0.4], settings={
            "has_filament_switcher": "0",
            "single_extruder_multi_material": "1",
        })
        capabilities = detect_capabilities(profile)
        self.assertIsNone(capabilities.automatic_switching)
        self.assertIsNone(capabilities.max_slots)

    def test_non_switching_reference(self):
        profile = SimpleNamespace(nozzle_diameters=[0.4], settings={
            "has_filament_switcher": "0",
            "single_extruder_multi_material": "0",
        })
        self.assertFalse(detect_capabilities(profile).automatic_switching)


if __name__ == "__main__":
    unittest.main()
