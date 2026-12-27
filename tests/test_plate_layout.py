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
        with patch("plate_layout.bambu_bbox", return_value=None), zipfile.ZipFile(io.BytesIO(), 'w') as archive:
            archive.writestr("3D/3dmodel.model", '<model><build><item objectid="2"/></build></model>')
            shifts, warnings = centered_object_translations(
                archive, {1: ["2"]}, SOURCE, TARGET
            )
        self.assertEqual(shifts["2"], (-128, -128))
        self.assertEqual(len(warnings), 1)

    def test_oversized_plate_warns_without_scaling(self):
        from unittest.mock import patch
        with patch("plate_layout.bambu_bbox", return_value=[0, 0, 240, 100]), zipfile.ZipFile(io.BytesIO(), 'w') as archive:
            archive.writestr("3D/3dmodel.model", '<model><build><item objectid="2"/></build></model>')
            shifts, warnings = centered_object_translations(
                archive, {1: ["2"]}, SOURCE, TARGET
            )
        self.assertEqual(shifts["2"], (-120, -50))
        self.assertEqual(len(warnings), 1)

    def parked_model(self, transform="1 0 0 0 1 0 0 0 1 700 700 0", component=""):
        mesh = '<object id="1"><mesh><vertices><vertex x="-10" y="-20" z="0"/><vertex x="10" y="20" z="10"/></vertices></mesh></object>'
        return ('<model><resources>' + mesh
                + '<object id="2"><components><component objectid="1"/></components></object>'
                + f'<object id="9"><components><component objectid="1" {component}/></components></object>'
                + '</resources><build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 50 100 5"/>'
                + f'<item objectid="9" transform="{transform}" printable="1"/></build></model>').encode()

    def test_parked_objects_do_not_affect_centering_or_transform_precision(self):
        from types import SimpleNamespace
        from universal_converter import translate_model
        data = self.parked_model("1.000000000000001 0 0 0 1 0 0 0 1 700.1234567890123 700 0")
        with zipfile.ZipFile(io.BytesIO(), 'w') as archive:
            archive.writestr("3D/3dmodel.model", data)
            shifts, warnings = centered_object_translations(archive, {1: ["2"]}, SOURCE, TARGET)
        self.assertEqual(shifts["2"], (-50, -100))
        self.assertEqual(shifts["9"], (0, 0))
        self.assertEqual(warnings, ["Preserved positions of 1 off-plate object(s); excluded from plate centering."])
        converted = translate_model(data, SimpleNamespace(bed=SOURCE), SimpleNamespace(bed=TARGET), shifts)
        import re
        parked = rb'<item objectid="9"[^>]*>'
        self.assertEqual(re.search(parked, data).group(), re.search(parked, converted).group())

    def test_unassigned_geometry_on_source_or_target_plate_is_rejected(self):
        larger = BedGeometry(((0, 0), (800, 0), (800, 800), (0, 800)))
        cases = [
            ("1 0 0 0 1 0 0 0 1 50 100 0", "", TARGET),
            ("1 0 0 0 1 0 0 0 1 260 100 0", "", TARGET),
            ("1 0 0 0 1 0 0 0 1 700 700 0", "", larger),
            ("1 0 0 0 1 0 0 0 1 700 100 0", 'transform="1 0 0 0 1 0 0 0 1 -650 0 0"', TARGET),
        ]
        for transform, component, target in cases:
            with self.subTest(transform=transform, component=component), zipfile.ZipFile(io.BytesIO(), 'w') as archive:
                archive.writestr("3D/3dmodel.model", self.parked_model(transform, component))
                with self.assertRaisesRegex(ValueError, "Unassigned object 9.*plate"):
                    centered_object_translations(archive, {1: ["2"]}, SOURCE, target)

    def test_unknown_or_malformed_parked_geometry_is_rejected(self):
        for data in (
            self.parked_model().replace(b'component objectid="1" ', b'component objectid="99" '),
            self.parked_model("1 0 0 0 1 0 0 0 1 nan 700 0"),
            self.parked_model().replace(b'component objectid="1" ', b'component objectid="9" '),
        ):
            with self.subTest(data=data), zipfile.ZipFile(io.BytesIO(), 'w') as archive:
                archive.writestr("3D/3dmodel.model", data)
                with self.assertRaises(ValueError):
                    centered_object_translations(archive, {1: ["2"]}, SOURCE, TARGET)


if __name__ == "__main__":
    unittest.main()
