import unittest
from layer_changes import validate_layer_changes, prepare_layer_changes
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

    def test_empty_entries_for_deleted_plates_are_harmless(self):
        plates = b"".join(
            f'<plate><plate_info id="{pid}"/><mode value="MultiExtruder"/></plate>'.encode()
            for pid in range(1, 14)
        )
        data = b"<custom_gcodes_per_layer>" + plates + b"</custom_gcodes_per_layer>"
        self.assertEqual(validate_layer_changes(data, 9, {pid: [] for pid in range(1, 12)}), [])
        mixed = LAYER_CHANGES.replace(
            b"</custom_gcodes_per_layer>",
            b'<plate><plate_info id="12"/><mode value="MultiExtruder"/></plate></custom_gcodes_per_layer>',
        )
        self.assertEqual(validate_layer_changes(mixed, 5, {1: ["1"]}),
                         validate_layer_changes(LAYER_CHANGES, 5, {1: ["1"]}))

    def test_empty_orphan_entries_still_require_valid_metadata(self):
        for body in (
            b'<plate_info id="0"/>',
            b'<plate_info id="-1"/>',
            b'<plate_info/>',
            b'<plate_info id="12"/><plate_info id="13"/>',
            b'<plate_info id="12"/><mode value="unknown"/>',
            b'<plate_info id="12"/><mode value="MultiExtruder" gcode="G28"/>',
            b'<plate_info id="12"/><code gcode="G28"/>',
            b'<plate_info id="12"/><mode value="MultiExtruder"><code/></mode>',
            b'<plate_info id="12"/>G28',
            b'<plate_info id="12"/></plate><plate><plate_info id="12"/>',
        ):
            with self.subTest(body=body), self.assertRaises(ValueError):
                validate_layer_changes(b"<custom_gcodes_per_layer><plate>" + body
                                       + b"</plate></custom_gcodes_per_layer>", 9, {1: []})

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

    def test_prepare_trailing_split_export_preserves_active_xml_exactly(self):
        original = LAYER_CHANGES.replace(b'</custom_gcodes_per_layer>',
                                         '<!-- café: <plate> is just comment text -->\n</custom_gcodes_per_layer>'.encode())
        orphan = b'<plate><plate_info id="2"/><layer top_z="0.8" type="2" extruder="2" gcode="tool_change"/><mode value="MultiAsSingle"/></plate>'
        data = original.replace(b'</custom_gcodes_per_layer>', orphan + b'</custom_gcodes_per_layer>')
        result = prepare_layer_changes(data, 5, {1: ["1"]})
        self.assertEqual(result.data, original)
        self.assertEqual(result.events, validate_layer_changes(original, 5, {1: ["1"]}))
        self.assertEqual(result.removed_plates, (2,))
        self.assertEqual(result.removed_events, 1)
        self.assertIn('preserved 4 transitions', result.warning())
        # The low-level strict validator still refuses unmatched transitions.
        with self.assertRaises(ValueError):
            validate_layer_changes(data, 5, {1: ["1"]})

    def test_prepare_keeps_empty_orphans_without_rewriting(self):
        data = LAYER_CHANGES.replace(b'</custom_gcodes_per_layer>',
                b'<plate><plate_info id="12"/><mode value="MultiExtruder"/></plate></custom_gcodes_per_layer>')
        result = prepare_layer_changes(data, 5, {1: []})
        self.assertEqual(result.data, data)
        self.assertEqual(result.removed_plates, ())
        self.assertIsNone(result.warning())

    def test_prepare_never_hides_invalid_orphan_commands(self):
        for node in (
            b'<layer top_z="0.8" type="2" extruder="2" gcode="G28"/>',
            b'<layer top_z="0.8" type="2" extruder="9" gcode="tool_change"/>',
            b'<layer top_z="nan" type="2" extruder="2" gcode="tool_change"/>',
            b'<layer top_z="0.8" type="2" extruder="2" gcode="tool_change" extra="G28"/>',
            b'<mode value="Unknown"/>',
            b'<code gcode="G28"/>',
        ):
            data = LAYER_CHANGES.replace(b'</custom_gcodes_per_layer>',
                    b'<plate><plate_info id="2"/>' + node + b'</plate></custom_gcodes_per_layer>')
            with self.subTest(node=node), self.assertRaises(ValueError):
                prepare_layer_changes(data, 5, {1: []})

    def test_prepare_rejects_incomplete_or_ambiguous_plate_mapping(self):
        active = b'<plate><plate_info id="1"/><layer top_z="0.8" type="2" extruder="2" gcode="tool_change"/></plate>'
        orphan = b'<plate><plate_info id="3"/><layer top_z="0.8" type="2" extruder="2" gcode="tool_change"/></plate>'
        for data, plates in (
            (b'<custom_gcodes_per_layer>' + orphan + b'</custom_gcodes_per_layer>', {1: []}),
            (b'<custom_gcodes_per_layer>' + active + orphan + b'</custom_gcodes_per_layer>', {1: [], 2: []}),
            (b'<custom_gcodes_per_layer>' + active + orphan + b'</custom_gcodes_per_layer>', {1: []}),
        ):
            with self.subTest(data=data, plates=plates), self.assertRaises(ValueError):
                prepare_layer_changes(data, 5, plates)


if __name__ == "__main__":
    unittest.main()
