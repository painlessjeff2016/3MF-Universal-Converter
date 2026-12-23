"""Optional private real-project regression; project contents never enter source control."""
import os
from pathlib import Path
import sys
import struct
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_project import check_project, compare_archives, ROOT


class ArchiveComparison(unittest.TestCase):
    def test_only_pythons_default_for_unspecified_attributes_is_normalized(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def archive(name, attributes, payload=b'unchanged'):
                path = root / name
                with zipfile.ZipFile(path, 'w') as z:
                    info = zipfile.ZipInfo('payload.bin')
                    info.external_attr = attributes
                    z.writestr(info, payload)
                # zipfile itself supplies defaults for zero. This fixture
                # needs the actual unspecified value seen in Bambu archives.
                data = bytearray(path.read_bytes())
                struct.pack_into('<I', data, data.index(b'PK\x01\x02') + 38, attributes)
                path.write_bytes(data)
                return path

            source = archive('source.zip', 0)
            oracle = archive('python.zip', 0o600 << 16)
            native = archive('rust.zip', 0)
            self.assertEqual(compare_archives(oracle, native, source), 1)
            for source_attr, py_attr, rust_attr in (
                    (0o600 << 16, 0o600 << 16, 0),
                    (0, 0o644 << 16, 0),
                    (0, 0o600 << 16, 0o644 << 16)):
                with self.subTest(attributes=(source_attr, py_attr, rust_attr)):
                    with self.assertRaisesRegex(AssertionError, 'external_attr'):
                        compare_archives(archive('python.zip', py_attr), archive('rust.zip', rust_attr),
                                         archive('source.zip', source_attr))
            with self.assertRaisesRegex(AssertionError, 'Payload'):
                compare_archives(archive('python.zip', 0o600 << 16), archive('rust.zip', 0, b'changed'),
                                 archive('source.zip', 0))


class RealProject(unittest.TestCase):
    @unittest.skipUnless(os.environ.get('CONVERTER_SAMPLE'), 'Set CONVERTER_SAMPLE for real-project parity')
    def test_private_project(self):
        binary = os.environ.get('RUST_CONVERTER', ROOT/'target/debug'/('3mf-convert.exe' if os.name == 'nt' else '3mf-convert'))
        result = check_project(os.environ['CONVERTER_SAMPLE'], os.environ.get('CONVERTER_REFERENCE', ROOT/'ad5x_template.json'), binary)
        self.assertEqual(result['parity'], 'passed')
