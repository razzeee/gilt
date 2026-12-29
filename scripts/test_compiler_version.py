import os
from contextlib import chdir
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from compiler_version import reference_version
import linux_manifest
import stage_source


ROOT = Path(__file__).resolve().parents[1]
CHECK = ROOT / "scripts/compiler_version.py"


class CompilerVersion(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)

    def prepare(self, version):
        (self.root / "VERSION").write_text(version + "\n")
        package = f'name = "gilt"\nversion = "{version}"\n'
        (self.root / "Cargo.toml").write_text("[package]\n" + package)
        (self.root / "Cargo.lock").write_text("[[package]]\n" + package)

    def test_checkout(self):
        result = subprocess.run([sys.executable, CHECK], cwd=ROOT, capture_output=True, check=True)
        self.assertEqual(result.stdout, (ROOT / "VERSION").read_bytes())

    def test_release_month_changes_only_at_preparation(self):
        for version in ("2026.12.0-alpha.1", "2026.12.0-rc.2", "2026.12.0", "2026.12.1",
                        "2027.1.0-alpha.1"):
            self.prepare(version)
            for epoch in ("1796083200", "1798761600"):
                result = subprocess.run([sys.executable, CHECK], cwd=self.root, capture_output=True,
                                        env=dict(os.environ, SOURCE_DATE_EPOCH=epoch), check=True)
                self.assertEqual(result.stdout, f"{version}\n".encode())

    def test_invalid_even_if_cargo_agrees(self):
        for version in ("", "026.1.0", "2026.0.0", "2026.01.0", "2026.13.0", "2026.1.-1",
                        "2026.1.01", "2026.1.0-alpha.0", "2026.1.0-alpha.01", "2026.1.0-alpha",
                        "2026.1.0+build", "2026.1.0 ", "2026.1.0-rc.2.3",
                        "2026.1.18446744073709551616"):
            with self.subTest(version=version):
                self.prepare(version)
                with self.assertRaisesRegex(ValueError, "VERSION"):
                    reference_version(self.root)

    def test_missing_or_conflicting_input(self):
        for name in ("VERSION", "Cargo.toml", "Cargo.lock"):
            with self.subTest(name=name):
                self.prepare("2027.1.0")
                path = self.root / name
                path.write_text(path.read_text().replace("2027.1.0", "2027.1.1"))
                with self.assertRaisesRegex(ValueError, "VERSION"):
                    reference_version(self.root)
                path.unlink()
                with self.assertRaisesRegex(FileNotFoundError, name):
                    reference_version(self.root)

    def test_conflict_blocks_packaging_before_toolchain_probes(self):
        self.prepare("2027.1.0")
        (self.root / "VERSION").write_text("2027.1.1\n")
        archive = self.root / "gilt-2027.1.0-x86_64-unknown-linux-gnu.tar.gz"
        with chdir(self.root):
            with self.assertRaisesRegex(ValueError, "VERSION"):
                stage_source.package(archive, {}, self.root)
            with self.assertRaisesRegex(ValueError, "VERSION"):
                linux_manifest.manifest_fields(archive, self.root)
