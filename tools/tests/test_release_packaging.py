"""Portable package contents, integrity and fallback separation."""
from pathlib import Path
import sys
import tempfile
import unittest
import zipfile

if sys.version_info >= (3, 11):
    from tools import package_release as packaging


@unittest.skipIf(sys.version_info < (3, 11), "Release tooling requires Python 3.11+")
class ReleasePackagingTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.binaries = self.root / "binaries"
        self.binaries.mkdir()
        for executable in ("3mf-universal-converter", "3mf-convert", packaging.APP):
            for suffix in ("", ".exe"):
                (self.binaries / (executable + suffix)).write_bytes(b"fake executable\x00")
        self.commit = "a" * 40

    def package(self, engine="rust", system="Linux"):
        return packaging.build(engine, system, self.binaries,
                               self.root / engine / system, self.commit)

    def test_rust_includes_gui_cli_icons_license_and_source_identity(self):
        for system in ("Linux", "Windows"):
            archive = self.package(system=system)
            meta, files = packaging.verify(archive)
            self.assertEqual(meta["commit"], self.commit)
            self.assertEqual(len(meta["executables"]), 2)
            prefix = meta["folder"] + "/"
            self.assertEqual(files[prefix + "assets/universal-icon.png"],
                             (packaging.ROOT / "assets/universal-icon.png").read_bytes())
            self.assertIn(prefix + "LICENSE", files)
            self.assertTrue(archive.with_name(archive.name + ".sha256").is_file())

    def test_python_fallback_cannot_overwrite_the_rust_executable(self):
        archive = self.package(engine="python", system="Windows")
        meta, files = packaging.verify(archive)
        self.assertEqual(meta["executables"], ["3MF-Universal-Converter-Python.exe"])
        self.assertNotIn(meta["folder"] + "/3MF-Universal-Converter.exe", files)
        self.assertEqual((self.binaries / (packaging.APP + ".exe")).read_bytes(), b"fake executable\x00")

    def test_existing_archive_is_never_overwritten(self):
        archive = self.package()
        original = archive.read_bytes()
        with self.assertRaises(FileExistsError):
            self.package()
        self.assertEqual(archive.read_bytes(), original)

    def test_modified_member_and_unsafe_paths_are_rejected(self):
        archive = self.package(system="Windows")
        meta, files = packaging.verify(archive)
        files[meta["folder"] + "/LICENSE"] = b"modified"
        damaged = self.root / "damaged.zip"
        with zipfile.ZipFile(damaged, "w") as z:
            for path, data in files.items():
                z.writestr(path, data)
        with self.assertRaisesRegex(ValueError, "checksum"):
            packaging.verify(damaged)
        unsafe = self.root / "unsafe.zip"
        with zipfile.ZipFile(unsafe, "w") as z:
            z.writestr("../outside", b"unsafe")
        with self.assertRaisesRegex(ValueError, "Unsafe"):
            packaging.verify(unsafe)

    def test_collect_requires_all_four_packages_and_the_exact_commit(self):
        self.package()
        with self.assertRaisesRegex(ValueError, "Expected matching"):
            packaging.collect(self.root, self.root / "incomplete", self.commit)
        for engine, system in (("rust", "Windows"), ("python", "Linux"), ("python", "Windows")):
            self.package(engine, system)
        with self.assertRaisesRegex(ValueError, "source commit"):
            packaging.collect(self.root, self.root / "wrong", "b" * 40)
        output = self.root / "collected"
        packaging.collect(self.root, output, self.commit)
        self.assertEqual(len((output / "SHA256SUMS").read_text().splitlines()), 4)
        for archive in output.iterdir():
            if archive.name != "SHA256SUMS":
                packaging.verify(archive)

    def test_collect_rejects_a_replaced_archive_checksum(self):
        archive = self.package()
        archive.with_name(archive.name + ".sha256").write_text("wrong checksum")
        with self.assertRaisesRegex(ValueError, "Archive checksum"):
            packaging.collect(self.root, self.root / "output", self.commit)


if __name__ == "__main__":
    unittest.main()
