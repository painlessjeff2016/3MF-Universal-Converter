"""Run the native binary against the unchanged Python oracle and synthetic fixtures.

Run after cargo build --workspace: python3 -m unittest discover -s rust/tests -v
No printer, GUI, external files or third-party Python modules are needed.
"""
from copy import deepcopy
from pathlib import Path
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from universal_converter import convert
import bambu2ad5x
import settings_policy

FIXTURES = ROOT / 'rust/fixtures'
BINARY = Path(os.environ.get('RUST_CONVERTER', ROOT / 'target/debug' / ('3mf-convert.exe' if os.name == 'nt' else '3mf-convert')))


def canonical_xml(data):
    def visit(n):
        attributes = dict(n.attrib)
        if 'transform' in attributes:
            attributes['transform'] = tuple(round(float(v), 9) for v in attributes['transform'].split())
        return n.tag, attributes, (n.text or '').strip(), [visit(c) for c in n]
    return visit(ET.fromstring(data))


class Parity(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix='rust-parity-')
        self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name)
        self.compression = zipfile.ZIP_DEFLATED
        self.zip_extra = b''
        self.source_settings = json.loads((FIXTURES/'source-settings.json').read_text())
        self.reference = json.loads((FIXTURES/'reference.json').read_text())
        self.members = {
            '3D/3dmodel.model': (FIXTURES/'main.model').read_bytes(),
            '3D/Objects/part.model': (FIXTURES/'part.model').read_bytes(),
            'Metadata/model_settings.config': (FIXTURES/'model_settings.config').read_bytes(),
            'Metadata/plate_1.gcode': b'STALE',
            'Metadata/plate_2.json.md5': b'STALE',
            'Metadata/slice_info.config': b'STALE',
            'Metadata/filament_sequence.json': b'STALE',
            'Metadata/thumbnail.png': bytes(range(256)),
            'Custom/untouched.bin': b'\x00\xffopaque',
        }

    def write_inputs(self):
        source = self.path/'source with spaces é.3mf'
        reference = self.path/'reference.json'
        reference.write_text(json.dumps(self.reference), encoding='utf-8')
        with zipfile.ZipFile(source, 'w', self.compression) as archive:
            archive.comment = b'Preserve archive comment'
            payloads = {'Metadata/project_settings.config': json.dumps(self.source_settings).encode(), **self.members}
            for name, data in payloads.items():
                info = zipfile.ZipInfo(name, date_time=(2020, 2, 3, 4, 5, 6))
                info.external_attr = 0o100640 << 16
                info.compress_type = self.compression
                info.extra = self.zip_extra
                info.comment = b'entry comment'
                # ZipInfo normalizes backslashes on Windows at construction.
                # Keep exact archive bytes for the unsafe-name regression tests.
                info.filename = info.orig_filename = name
                archive.writestr(info, data)
        return source, reference

    def native(self, source, reference, output, *args):
        return subprocess.run([str(BINARY), str(source), '--reference', str(reference), '-o', str(output), '--json', *args], capture_output=True, text=True, timeout=30)

    def compare(self, monochrome=False):
        source, reference = self.write_inputs()
        original_source = source.read_bytes()
        original_reference = reference.read_bytes()
        self.case_number = getattr(self, 'case_number', 0) + 1
        pyout, rsout = self.path/f'python-{self.case_number}.3mf', self.path/f'rust-{self.case_number}.3mf'
        report = convert(source, reference, pyout, force_monochrome=monochrome)
        native = self.native(source, reference, rsout, *(['--force-monochrome'] if monochrome else []), '--progress')
        self.assertEqual(native.returncode, 0, native.stderr)
        actual = json.loads(native.stdout)
        # Set iteration order differs between languages; report membership is contractual.
        self.assertEqual({k: sorted(v) for k, v in report.items()}, {k: sorted(v) for k, v in actual.items()})
        self.assertIn('3MF_PROGRESS|100|Conversion complete', native.stderr)
        with zipfile.ZipFile(pyout) as p, zipfile.ZipFile(rsout) as r, zipfile.ZipFile(source) as original:
            self.assertIsNone(r.testzip())
            self.assertEqual(p.namelist(), r.namelist())
            self.assertEqual(p.comment, r.comment)
            for name in p.namelist():
                if name == 'Metadata/project_settings.config':
                    self.assertEqual(json.loads(p.read(name)), json.loads(r.read(name)))
                elif name.endswith('.model') or name == 'Metadata/model_settings.config':
                    self.assertEqual(canonical_xml(p.read(name)), canonical_xml(r.read(name)), name)
                else:
                    self.assertEqual(p.read(name), r.read(name), name)
                self.assertEqual(original.getinfo(name).date_time, r.getinfo(name).date_time)
                self.assertEqual(original.getinfo(name).external_attr, r.getinfo(name).external_attr)
                self.assertEqual(original.getinfo(name).comment, r.getinfo(name).comment)
                self.assertEqual(p.getinfo(name).extra, r.getinfo(name).extra)
        self.assertEqual(source.read_bytes(), original_source)
        self.assertEqual(reference.read_bytes(), original_reference)
        return rsout

    def reject(self, monochrome=False, strict=False):
        source, reference = self.write_inputs()
        output = self.path/'rejected.3mf'
        with self.assertRaises((ValueError, KeyError, OSError, ET.ParseError)):
            convert(source, reference, output, force_monochrome=monochrome)
        result = self.native(source, reference, output, *(['--force-monochrome'] if monochrome else []), *(['--strict-materials'] if strict else []))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn('ERROR:', result.stderr)
        self.assertNotIn('panicked', result.stderr)
        self.assertFalse(output.exists())
        self.assertEqual(list(self.path.glob('.universal-*')), [])

    def test_multi_plate_external_components_and_calibration(self):
        self.compare()

    def add_parked_object(self, transform='1 0 0 0 1 0 0 0 1 700 700 0', component=''):
        self.members['3D/3dmodel.model'] = self.members['3D/3dmodel.model'].replace(
            b'</resources>',
            f'<object id="9"><components><component objectid="10" p:path="/3D/Objects/part.model" {component}/></components></object></resources>'.encode(),
        ).replace(b'</build>', f'<item objectid="9" transform="{transform}" printable="1"/></build>'.encode())
        self.members['Metadata/model_settings.config'] = self.members['Metadata/model_settings.config'].replace(
            b'<plate>', b'<object id="9"><metadata key="extruder" value="2"/></object><plate>', 1,
        )

    def test_parked_objects_are_preserved_with_exact_transforms(self):
        self.add_parked_object('1.000000000000001 0 0 0 1 0 0 0 1 700.1234567890123 700 0')
        output = self.compare()
        import re
        with zipfile.ZipFile(output) as z:
            item = rb'<item objectid="9"[^>]*>'
            self.assertEqual(re.search(item, z.read('3D/3dmodel.model')).group(),
                             re.search(item, self.members['3D/3dmodel.model']).group())

    def test_unassigned_on_plate_object_is_rejected(self):
        self.add_parked_object('1 0 0 0 1 0 0 0 1 100 100 0')
        self.reject()

    def test_unassigned_object_cannot_become_on_another_target_plate(self):
        self.add_parked_object('1 0 0 0 1 0 0 0 1 700 100 0')
        self.reference['printable_area'] = ['0x0', '400x0', '400x400', '0x400']
        self.reject()

    def test_nested_parked_component_bounds_are_checked(self):
        self.add_parked_object('1 0 0 0 1 0 0 0 1 700 700 0', 'transform="1 0 0 0 1 0 0 0 1 -600 -600 0"')
        self.reject()

    def test_manual_target(self):
        self.reference.update(has_filament_switcher='0', single_extruder_multi_material='0')
        self.compare()

    def test_ambiguous_switching(self):
        self.reference['has_filament_switcher'] = '0'
        self.compare()

    def test_missing_switching_flags(self):
        for k in ('has_filament_switcher', 'single_extruder_multi_material'):
            self.reference.pop(k)
        self.compare()

    def test_layer_transitions(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes()
        self.compare()

    def test_trailing_layer_export_records_are_trimmed_and_active_bytes_preserved(self):
        name = 'Metadata/custom_gcode_per_layer.xml'
        expected = (FIXTURES/'layer-changes.xml').read_bytes().replace(
            b'</custom_gcodes_per_layer>',
            '<!-- café: <plate> is comment text -->\n<plate><plate_info id="2"/><mode value="MultiExtruder"/></plate></custom_gcodes_per_layer>'.encode())
        orphan = b'<plate><plate_info id="3"/><layer top_z="0.8" type="2" extruder="2" gcode="tool_change"/></plate>'
        self.members[name] = expected.replace(b'</custom_gcodes_per_layer>', orphan + b'</custom_gcodes_per_layer>')
        output = self.compare()
        with zipfile.ZipFile(output) as z:
            self.assertEqual(z.read(name), expected)

    def test_trailing_layer_cleanup_rejects_unsafe_commands(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes().replace(
            b'</custom_gcodes_per_layer>',
            b'<plate><plate_info id="2"/></plate><plate><plate_info id="3"/><layer top_z="0.8" type="2" extruder="2" gcode="G28"/></plate></custom_gcodes_per_layer>')
        self.reject()

    def test_trailing_layer_cleanup_requires_all_active_plates(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes().replace(
            b'</custom_gcodes_per_layer>',
            b'<plate><plate_info id="3"/><layer top_z="0.8" type="2" extruder="2" gcode="tool_change"/></plate></custom_gcodes_per_layer>')
        self.reject()

    def test_empty_layer_entries_for_deleted_plates_are_preserved(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (
            b'<custom_gcodes_per_layer><plate><plate_info id="1"/><mode value="MultiExtruder"/></plate>'
            b'<plate><plate_info id="12"/><mode value="MultiExtruder"/></plate></custom_gcodes_per_layer>'
        )
        self.compare()

    def test_deleted_plate_placeholders_do_not_lose_real_transitions(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes().replace(
            b'</custom_gcodes_per_layer>',
            b'<plate><plate_info id="12"/><mode value="MultiExtruder"/></plate></custom_gcodes_per_layer>',
        )
        self.compare()

    def test_actual_layer_changes_on_a_missing_plate_are_rejected(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes().replace(
            b'plate_info id="1"', b'plate_info id="12"',
        )
        self.reject()

    def test_executable_commands_in_empty_missing_plate_entries_are_rejected(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (
            b'<custom_gcodes_per_layer><plate><plate_info id="12"/><mode value="MultiExtruder"/>'
            b'<code gcode="G28"/></plate></custom_gcodes_per_layer>'
        )
        self.reject()

    def test_monochrome(self):
        self.reference.update(filament_colour=['#000000'], filament_type=['PLA'], filament_settings_id=['Black PLA'], different_settings_to_system=['', '', ''], inherits_group=['Process', 'PLA', 'Machine'])
        self.compare(monochrome=True)

    def test_calibration_variants(self):
        self.reference.update(filament_self_index=['1', '1', '2', '2'], filament_extruder_variant=['0', '1', '0', '1'], nozzle_temperature=['220', '225', '210', '215'])
        self.compare()

    def test_missing_mesh_fallback(self):
        self.members['3D/Objects/part.model'] = b'<model><resources/></model>'
        self.compare()

    def test_oversized_mesh(self):
        self.members['3D/Objects/part.model'] = self.members['3D/Objects/part.model'].replace(b'x="10"', b'x="300"')
        self.compare()

    def test_fully_painted_different_base(self):
        self.members['3D/Objects/part.model'] = self.members['3D/Objects/part.model'].replace(b'paint_color="4"', b'paint_color="8"')
        self.compare()

    def test_bad_paint_is_preserved_with_warning(self):
        self.members['3D/Objects/part.model'] = self.members['3D/Objects/part.model'].replace(b'paint_color="4"', b'paint_color="INVALID"')
        self.compare()

    def test_unpainted_assignments(self):
        self.members['3D/Objects/part.model'] = self.members['3D/Objects/part.model'].replace(b' paint_color="4"', b'')
        self.compare()

    def test_settings_shapes(self):
        self.source_settings.update(layer_height=['0.08'], wall_loops=['3','4'], enable_support=1, fuzzy_skin='disabled_fuzzy')
        self.reference['fuzzy_skin'] = 'none'
        self.compare()

    def test_no_overwrite(self):
        source, reference = self.write_inputs()
        for output in (source, reference, self.path/'existing.3mf'):
            if not output.exists(): output.write_bytes(b'keep me')
            before = output.read_bytes()
            result = self.native(source, reference, output)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(output.read_bytes(), before)

    def test_nozzle_mismatch(self):
        self.reference['nozzle_diameter'] = ['0.6']
        self.reject()

    def test_multiple_nozzles(self):
        self.reference['nozzle_diameter'] = ['0.4', '0.4']
        self.reject()

    def test_missing_material(self):
        self.source_settings['filament_type'][0] = 'PETG'
        self.reject(strict=True)

    def test_bad_assignment(self):
        self.members['Metadata/model_settings.config'] = self.members['Metadata/model_settings.config'].replace(b'value="3"', b'value="4"')
        self.reject()

    def test_repeated_objects(self):
        self.members['Metadata/model_settings.config'] = self.members['Metadata/model_settings.config'].replace(b'key="object_id" value="3"', b'key="object_id" value="1"')
        self.reject()

    def test_non_consecutive_plates(self):
        self.members['Metadata/model_settings.config'] = self.members['Metadata/model_settings.config'].replace(b'key="plater_id" value="2"', b'key="plater_id" value="3"')
        self.reject()

    def test_unsafe_members(self):
        for name in ('../escape', '/absolute', 'bad\\path', 'C:/absolute', 'C:relative'):
            with self.subTest(name=name):
                self.members[name] = b'unsafe'
                source, reference = self.write_inputs()
                with zipfile.ZipFile(source) as z:
                    self.assertIn(name, [info.orig_filename for info in z.infolist()])
                # Python's Path.is_absolute differs for '/absolute' on Windows.
                # Native ZIP validation must reject it on every platform.
                output = self.path/'unsafe.3mf'
                result = self.native(source, reference, output)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('Unsafe archive member:', result.stderr)
                self.assertFalse(output.exists())
                del self.members[name]

    def test_bad_transform(self):
        self.members['3D/3dmodel.model'] = self.members['3D/3dmodel.model'].replace(b'1 0 0 0 1 0 0 0 1 50 100 5', b'1 0 nan')
        self.reject()

    def test_bad_units(self):
        self.members['3D/3dmodel.model'] = self.members['3D/3dmodel.model'].replace(b'millimeter', b'inch')
        self.reject()

    def test_bad_inheritance(self):
        self.reference['inherits_group'] = []
        self.reject()

    def test_executable_layer_command(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes().replace(b'tool_change', b'G28')
        self.reject()

    def test_non_increasing_layers(self):
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes().replace(b'1.6', b'1.0')
        self.reject()

    def test_layer_monochrome_rejected(self):
        self.reference.update(filament_colour=['#000000'], filament_type=['PLA'])
        self.members['Metadata/custom_gcode_per_layer.xml'] = (FIXTURES/'layer-changes.xml').read_bytes()
        self.reject(monochrome=True)

    def test_reference_3mf_and_bom_json(self):
        source, reference = self.write_inputs()
        reference.write_bytes(b'\xef\xbb\xbf' + reference.read_bytes())
        result = self.native(source, reference, self.path/'bom.3mf')
        self.assertEqual(result.returncode, 0, result.stderr)
        ref3mf = self.path/'reference.3mf'
        with zipfile.ZipFile(ref3mf, 'w') as z:
            z.writestr('Metadata/project_settings.config', json.dumps(self.reference))
        result = self.native(source, ref3mf, self.path/'ref3mf.3mf')
        self.assertEqual(result.returncode, 0, result.stderr)
        with zipfile.ZipFile(self.path/'bom.3mf') as a, zipfile.ZipFile(self.path/'ref3mf.3mf') as b:
            self.assertEqual(json.loads(a.read('Metadata/project_settings.config')), json.loads(b.read('Metadata/project_settings.config')))

    def test_explicit_material_substitution(self):
        self.source_settings['filament_type'] = ['PLA-CF'] * len(self.source_settings['filament_colour'])
        source, reference = self.write_inputs()
        output = self.path/'mapped.3mf'
        denied = self.native(source, reference, output, '--strict-materials')
        self.assertNotEqual(denied.returncode, 0)
        self.assertFalse(output.exists())
        auto = self.native(source, reference, self.path/'auto.3mf')
        self.assertEqual(auto.returncode, 0, auto.stderr)
        self.assertTrue(any('Automatic material substitution: PLA-CF -> PLA' in w for w in json.loads(auto.stdout)['warnings']))
        result = self.native(source, reference, output, '--map-material', 'PLA-CF=PLA', '--strict-materials')
        self.assertEqual(result.returncode, 0, result.stderr)
        with zipfile.ZipFile(output) as z:
            settings = json.loads(z.read('Metadata/project_settings.config'))
            self.assertEqual(settings['filament_colour'], self.source_settings['filament_colour'])
            self.assertEqual(settings['filament_type'], ['PLA'] * len(self.source_settings['filament_colour']))
        self.assertTrue(any('PLA-CF -> PLA' in w for w in json.loads(result.stdout)['warnings']))

    def test_cli_default_output_and_error(self):
        source, reference = self.write_inputs()
        result = subprocess.run([str(BINARY), str(source), '--reference', str(reference)], capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(source.with_name(source.stem+'_Target.3mf').exists())
        self.assertIn('Saved:', result.stdout)
        result = subprocess.run([str(BINARY), '--reference', str(reference), '--printer-suffix'], capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), 'Target')
        result = subprocess.run([str(BINARY), str(source)], capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 2)
        self.assertIn('--reference', result.stderr)

    def test_duplicate_member_rejected_by_native(self):
        source, reference = self.write_inputs()
        import warnings
        with warnings.catch_warnings():
            warnings.simplefilter('ignore', UserWarning)
            with zipfile.ZipFile(source, 'a') as z:
                z.writestr('Metadata/model_settings.config', self.members['Metadata/model_settings.config'])
        output = self.path/'duplicate.3mf'
        result = self.native(source, reference, output)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Duplicate archive members', result.stderr)
        self.assertFalse(output.exists())

    def test_zip_extra_fields(self):
        unknown = struct.pack('<HH', 0xCAFE, 5) + b'\x00\xffabc'
        timestamp = struct.pack('<HHBI', 0x5455, 5, 1, 1700000000)
        ntfs = struct.pack('<HHIHHQQQ', 0x000A, 32, 0, 1, 24, *([133444736000000000]*3))
        self.zip_extra = unknown + timestamp + ntfs
        self.compare()

    def test_zip_compression_codecs(self):
        for codec in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED, zipfile.ZIP_BZIP2, zipfile.ZIP_LZMA):
            with self.subTest(codec=codec):
                self.compression = codec
                self.compare()

    def test_namespaced_painted_filament_usage(self):
        self.reference.update(has_filament_switcher='0', single_extruder_multi_material='0')
        self.members['3D/Objects/part.model'] = self.members['3D/Objects/part.model'].replace(b'<model>', b'<model xmlns:slic3rpe="urn:paint">').replace(b'paint_color="4"', b'slic3rpe:mmu_segmentation="4"')
        self.compare()

    def test_inline_mesh_and_nested_components(self):
        part = self.members['3D/Objects/part.model']
        mesh = part[part.index(b'<mesh>'):part.index(b'</mesh>')+7]
        model = self.members['3D/3dmodel.model']
        # Store geometry in the root and compose two transforms before build placement.
        model = model.replace(b'<resources>', b'<resources><object id="10">'+mesh+b'</object><object id="11"><components><component objectid="10" transform="2 0 0 0 2 0 0 0 1 7 8 9"/></components></object>')
        model = model.replace(b'objectid="10" p:path="/3D/Objects/part.model"', b'objectid="11"')
        self.members['3D/3dmodel.model'] = model
        del self.members['3D/Objects/part.model']
        self.compare()

    def test_quoted_xml_and_unknown_extensions_preserved(self):
        self.members['3D/3dmodel.model'] = self.members['3D/3dmodel.model'].replace(b'<build>', b'<!-- transform="do not edit" --><build>')
        self.members['Custom/extension.xml'] = b'<extension opaque="yes">unchanged</extension>'
        self.compare()

    def test_all_process_keys_and_json_shapes(self):
        # Exercise every classified process option, not only common string settings.
        cases = [('source', 'target'), (1, 2), (1, 2.0), (1.0, 2),
                 (True, False), (None, None), ({'value': 1}, {'value': 2}),
                 (['source'], 'target'), ('source', ['target']),
                 (['a', 'a'], ['b']), (['a', 'b'], ['b']),
                 ([True, 1], ['target']), ([1, 1.0], ['target']),
                 ([9007199254740993, 9007199254740992.0], ['target'])]
        original_s, original_t = deepcopy(self.source_settings), deepcopy(self.reference)
        for source, target in cases:
            with self.subTest(source=source, target=target):
                self.source_settings, self.reference = deepcopy(original_s), deepcopy(original_t)
                for key in bambu2ad5x.PRINT_OPTS:
                    if settings_policy.classify(key) == 'process':
                        self.source_settings[key] = deepcopy(source)
                        self.reference[key] = deepcopy(target)
                self.compare()

    def test_numeric_and_whitespace_slot_assignments(self):
        original_s, original_t = deepcopy(self.source_settings), deepcopy(self.reference)
        for value, target in [(1.8, 0.0), (True, False), (' +2 ', '1'), (0, 1)]:
            with self.subTest(value=value):
                self.source_settings, self.reference = deepcopy(original_s), deepcopy(original_t)
                for key in settings_policy.SLOT_ASSIGNMENTS:
                    self.source_settings[key], self.reference[key] = value, target
                self.compare()

    def test_numeric_calibration_row_owners(self):
        self.reference.update(filament_self_index=[1.0, 1, 2.0, 2], filament_extruder_variant=['0', '1', '0', '1'], nozzle_temperature=['220', '225', '210', '215'])
        self.compare()

    def test_target_integrations_truthiness(self):
        self.reference['post_process'] = 0
        self.reference['plugins'] = {}
        self.compare()

    def test_policy_snapshot_matches_baseline(self):
        names = dict(print=bambu2ad5x.PRINT_OPTS, filament=bambu2ad5x.FILAMENT_OPTS, printer=bambu2ad5x.PRINTER_OPTS, extra=bambu2ad5x.PER_FILAMENT_EXTRA, trusted=settings_policy.TRUSTED_ONLY, multimaterial=settings_policy.MULTIMATERIAL, protected=settings_policy.PROTECTED_AUTHOR, slots=settings_policy.SLOT_ASSIGNMENTS)
        snapshot = json.loads((ROOT/'crates/converter-core/src/policy_keys.json').read_text())
        self.assertEqual(snapshot, {k: sorted(v) for k, v in names.items()})


if __name__ == '__main__': unittest.main()
