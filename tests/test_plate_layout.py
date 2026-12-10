import unittest
import io
import zipfile

from printer_profile import BedGeometry
from plate_layout import (
    parse_plate_layout,
    plate_center,
    object_translations,
    centered_object_translations,
)


SOURCE = BedGeometry((
    (0, 0),
    (256, 0),
    (256, 256),
    (0, 256),
))

TARGET = BedGeometry((
    (-110, -110),
    (110, -110),
    (110, 110),
    (-110, 110),
))

DOBBY = {
    1: ["6"],
    2: ["2", "9"],
    3: ["4", "25"],
    4: ["12"],
    5: ["15"],
    6: ["18"],
}


class TestPlateLayout(unittest.TestCase):

    def test_first_plate(self):
        self.assertEqual(
            plate_center(1, 6, TARGET),
            (0, 0),
        )

    def test_second_plate(self):
        self.assertEqual(
            plate_center(2, 6, TARGET),
            (264, 0),
        )

    def test_fourth_plate(self):
        self.assertEqual(
            plate_center(4, 6, TARGET),
            (0, -264),
        )

    def test_dobby_assignments(self):
        shifts = object_translations(
            DOBBY, SOURCE, TARGET
        )

        self.assertEqual(len(shifts), 8)
        self.assertEqual(shifts["6"], (-128, -128))

    def test_relative_position_preserved(self):
        shifts = object_translations(
            DOBBY, SOURCE, TARGET
        )

        for plate, objects in DOBBY.items():
            sx, sy = plate_center(plate, 6, SOURCE)
            tx, ty = plate_center(plate, 6, TARGET)

            for obj in objects:
                dx, dy = shifts[obj]

                self.assertAlmostEqual(
                    sx + 15 + dx - tx, 15
                )

                self.assertAlmostEqual(
                    sy - 20 + dy - ty, -20
                )

    def test_repeated_instance_rejected(self):
        with self.assertRaises(ValueError):
            object_translations(
                {1: ["6"], 2: ["6"]},
                SOURCE,
                TARGET,
            )

    def test_parse_metadata(self):
        data = b"""
        <config>
          <plate>
            <metadata key="plater_id" value="1"/>
            <model_instance>
              <metadata key="object_id" value="6"/>
            </model_instance>
          </plate>
        </config>
        """

        self.assertEqual(
            parse_plate_layout(data),
            {1: ["6"]},
        )


    def test_center_real_mesh_bounds_per_plate(self):
        # Two separated objects on plate 1, one on plate 2.
        mesh = '<object id="1"><mesh><vertices><vertex x="-10" y="-20" z="0"/><vertex x="10" y="20" z="10"/></vertices></mesh></object>'
        model = '<model><resources>' + mesh + '</resources><build>'
        # Distinct build IDs referencing identical mesh via components.
        resources = ''.join(f'<object id="{i}"><components><component objectid="1"/></components></object>' for i in (2, 3, 4))
        model = '<model><resources>' + mesh + resources + '</resources><build>'
        for i, x, y in ((2, 50, 100), (3, 90, 120), (4, 420, 80)):
            model += f'<item objectid="{i}" transform="1 0 0 0 1 0 0 0 1 {x} {y} 5"/>'
        model += '</build></model>'
        with zipfile.ZipFile(io.BytesIO(), 'w') as archive:
            archive.writestr("3D/3dmodel.model", model)
            shifts, warnings = centered_object_translations(
                archive, {1: ["2", "3"], 2: ["4"]}, SOURCE, TARGET
            )
        self.assertEqual(shifts["2"], (-70, -110))
        self.assertEqual(shifts["3"], shifts["2"])
        self.assertEqual(shifts["4"], (-156, -80))
        self.assertEqual(warnings, [])

    def test_missing_bounds_falls_back(self):
        from unittest.mock import patch
        with patch("plate_layout.bambu_bbox", return_value=None):
            shifts, warnings = centered_object_translations(
                None, {1: ["2"]}, SOURCE, TARGET
            )
        self.assertEqual(shifts["2"], (-128, -128))
        self.assertEqual(len(warnings), 1)

    def test_oversized_plate_warns_without_scaling(self):
        from unittest.mock import patch
        with patch("plate_layout.bambu_bbox", return_value=[0, 0, 240, 100]):
            shifts, warnings = centered_object_translations(
                None, {1: ["2"]}, SOURCE, TARGET
            )
        self.assertEqual(shifts["2"], (-120, -50))
        self.assertEqual(len(warnings), 1)


if __name__ == "__main__":
    unittest.main()
