import unittest

from printer_profile import BedGeometry
from plate_layout import (
    parse_plate_layout,
    plate_center,
    object_translations,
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


if __name__ == "__main__":
    unittest.main()
