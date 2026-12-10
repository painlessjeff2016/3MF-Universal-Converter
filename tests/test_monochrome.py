import unittest

from monochrome import (
    remove_color_painting,
    remap_model_settings,
    monochrome_settings,
)


class TestMonochrome(unittest.TestCase):

    def test_remove_color_only(self):
        source = (
            b'<model><triangle v1="0" v2="1" v3="2" '
            b'paint_color="ABC" paint_supports="DEF" '
            b'paint_seam="123"/></model>'
        )

        result = remove_color_painting(source)

        self.assertNotIn(b'paint_color=', result)
        self.assertIn(b'paint_supports="DEF"', result)
        self.assertIn(b'paint_seam="123"', result)
        self.assertIn(b'v1="0" v2="1" v3="2"', result)

    def test_prusa_color_painting(self):
        source = (
            b'<model xmlns:slic3rpe="urn:test">'
            b'<triangle slic3rpe:mmu_segmentation="ABC" '
            b'slic3rpe:custom_supports="DEF"/>'
            b'</model>'
        )

        result = remove_color_painting(source)

        self.assertNotIn(b'mmu_segmentation=', result)
        self.assertIn(b'custom_supports="DEF"', result)

    def test_object_assignments(self):
        source = (
            b'<config><object id="12">'
            b'<metadata key="extruder" value="4"/>'
            b'<metadata key="name" value="Dobby"/>'
            b'</object></config>'
        )

        result = remap_model_settings(source)

        self.assertIn(b'key="extruder" value="1"', result)
        self.assertIn(b'key="name" value="Dobby"', result)

    def test_plate_mapping(self):
        source = (
            b'<config><plate>'
            b'<metadata key="filament_maps" value="1 1 1 1"/>'
            b'<metadata key="filament_volume_maps" value="0 0 0 0"/>'
            b'</plate></config>'
        )

        result = remap_model_settings(source)

        self.assertIn(b'key="filament_maps" value="1"', result)
        self.assertIn(b'key="filament_volume_maps" value="0"', result)

    def test_single_filament_settings(self):
        source = {
            "filament_colour": ["#FFFFFF", "#000000"],
            "filament_type": ["PLA", "PLA"],
            "layer_height": "0.08",
            "enable_prime_tower": "1",
        }

        target = {
            "filament_colour": ["#26A69A"],
            "filament_type": ["PLA"],
        }

        result = monochrome_settings(source, target)

        self.assertEqual(
            result["filament_colour"], ["#26A69A"]
        )
        self.assertEqual(result["filament_type"], ["PLA"])
        self.assertEqual(result["enable_prime_tower"], "0")
        self.assertEqual(result["layer_height"], "0.08")


if __name__ == "__main__":
    unittest.main()
