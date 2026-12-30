from contextlib import chdir
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from compiler_version import read_version, reference_version
import check_reference_version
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

    def test_standalone_version_without_reference_files_or_tools(self):
        (self.root / "VERSION").write_text("2027.1.0-alpha.2\n")
        result = subprocess.run([sys.executable, CHECK], cwd=self.root, env={"PATH": str(self.root)},
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "2027.1.0-alpha.2\n")

    def test_reference_command_requires_both_metadata_files(self):
        (self.root / "VERSION").write_text("2027.1.0\n")
        result = subprocess.run([sys.executable, CHECK, "--reference"], cwd=self.root,
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Cargo.toml", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_standalone_command_and_trial_reader_reject_conflicts_without_cargo(self):
        cargo = self.root / "cargo"
        cargo.write_text("#!/bin/sh\n: > called\nexit 99\n")
        cargo.chmod(0o755)
        for name in ("Cargo.toml", "Cargo.lock"):
            with self.subTest(name=name):
                self.prepare("2027.1.0")
                path = self.root / name
                path.write_text(path.read_text().replace("2027.1.0", "2027.1.1"))
                expected = f"{name}: expected gilt version 2027.1.0 from VERSION"
                with self.assertRaisesRegex(ValueError, expected):
                    read_version(self.root)
                result = subprocess.run([sys.executable, CHECK], cwd=self.root, env={"PATH": str(self.root)},
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout, "")
                self.assertEqual(result.stderr.strip(), expected)
                self.assertFalse((self.root / "called").exists())

    def test_rebuild_rejects_changed_identifiers(self):
        help_report = {"defaults": {"edition": 1}, "legacy_file_schema": 1}
        check = {"schema_version": 2}
        web = {"target": "web", "abi": "gilt-js-v2"}
        wasm = {"target": "wasm", "abi": "gilt-wasm-v1"}
        modules = {"artifacts": [web, wasm]}
        check_reference_version.check_identifiers(help_report, check, modules)
        for report, field, wrong in (
            (help_report["defaults"], "edition", 2),
            (help_report, "legacy_file_schema", 2),
            (check, "schema_version", 3),
            (web, "abi", "gilt-js-v3"),
            (wasm, "abi", "gilt-wasm-v2"),
        ):
            with self.subTest(field=field, wrong=wrong), patch.dict(report, {field: wrong}):
                with self.assertRaisesRegex(ValueError, str(wrong)):
                    check_reference_version.check_identifiers(help_report, check, modules)

    def test_prepared_release_versions(self):
        for version in ("2026.12.0-alpha.1", "2026.12.0-rc.2", "2026.12.0", "2026.12.1",
                        "2027.1.0-alpha.1"):
            self.prepare(version)
            self.assertEqual(reference_version(self.root), version)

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
