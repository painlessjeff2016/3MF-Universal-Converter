"""Optional private real-project regression; project contents never enter source control."""
import os
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_project import check_project, ROOT


class RealProject(unittest.TestCase):
    @unittest.skipUnless(os.environ.get('CONVERTER_SAMPLE'), 'Set CONVERTER_SAMPLE for real-project parity')
    def test_private_project(self):
        binary = os.environ.get('RUST_CONVERTER', ROOT/'target/debug'/('3mf-convert.exe' if os.name == 'nt' else '3mf-convert'))
        result = check_project(os.environ['CONVERTER_SAMPLE'], os.environ.get('CONVERTER_REFERENCE', ROOT/'ad5x_template.json'), binary)
        self.assertEqual(result['parity'], 'passed')
