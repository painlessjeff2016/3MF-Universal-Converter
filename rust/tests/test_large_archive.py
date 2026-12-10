"""Opt-in generated ZIP64 checks; no multi-gigabyte fixture is stored on disk.

Set CONVERTER_LARGE_TESTS=1 after building the release CLI. A compressed zero
payload crosses 4 GiB while occupying only a few MiB on disk.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT/'rust/fixtures'
BINARY = Path(os.environ.get('RUST_CONVERTER', ROOT/'target/release'/('3mf-convert.exe' if os.name == 'nt' else '3mf-convert')))


@unittest.skipUnless(os.environ.get('CONVERTER_LARGE_TESTS') == '1', 'Set CONVERTER_LARGE_TESTS=1 for generated ZIP64 checks')
class LargeArchives(unittest.TestCase):
    def run_project(self, populate, inspect=None):
        with tempfile.TemporaryDirectory(prefix='3mf-zip64-') as directory:
            directory = Path(directory)
            source, output = directory/'source.3mf', directory/'converted.3mf'
            with zipfile.ZipFile(source, 'w', zipfile.ZIP_DEFLATED, compresslevel=1, allowZip64=True) as z:
                for name, fixture in [('Metadata/project_settings.config', 'source-settings.json'), ('3D/3dmodel.model', 'main.model'), ('Metadata/model_settings.config', 'model_settings.config'), ('3D/Objects/part.model', 'part.model')]:
                    z.writestr(name, (FIXTURES/fixture).read_bytes())
                populate(z)
            result = subprocess.run([str(BINARY), str(source), '--reference', str(FIXTURES/'reference.json'), '-o', str(output), '--json'], capture_output=True, text=True, timeout=180)
            self.assertEqual(result.returncode, 0, result.stderr)
            with zipfile.ZipFile(source) as before, zipfile.ZipFile(output) as after:
                self.assertEqual(before.namelist(), after.namelist())
                for info in before.infolist():
                    if info.filename == 'Metadata/project_settings.config' or info.filename == '3D/3dmodel.model':
                        continue
                    actual = after.getinfo(info.filename)
                    self.assertEqual((info.file_size, info.CRC), (actual.file_size, actual.CRC))
                self.assertEqual(json.loads(after.read('Metadata/project_settings.config'))['printer_model'], 'Target')
            if inspect:
                inspect(source, output)

    def test_more_than_65535_entries(self):
        def populate(z):
            for i in range(65536):
                z.writestr(f'Opaque/{i}', b'')
        self.run_project(populate)

    def test_member_larger_than_4_gib(self):
        original = {}
        def populate(z):
            block = bytes(1024 * 1024)
            with z.open('Opaque/large.bin', 'w', force_zip64=True) as payload:
                for _ in range(4097):
                    payload.write(block)
            original['size'] = z.getinfo('Opaque/large.bin').file_size
        def inspect(source, output):
            with zipfile.ZipFile(output) as z:
                info = z.getinfo('Opaque/large.bin')
                self.assertGreater(info.file_size, 2**32)
                self.assertGreaterEqual(info.extract_version, 45)
                with z.open(info) as f:
                    self.assertEqual(f.read(64), bytes(64))
        self.run_project(populate, inspect)
        self.assertGreater(original['size'], 2**32)
