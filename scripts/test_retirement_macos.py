import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from scripts import retirement_macos as mac


class MacHosts(unittest.TestCase):
    def test_partial_reports_cannot_qualify_either_host(self):
        revision = "a" * 40
        pins = {"macos-arm64": {"exe": "1" * 64, "dylib": "2" * 64},
                "macos-x86_64": {"exe": "3" * 64}}
        errors = mac.validate_macos([], revision, pins)
        self.assertIn("macos-arm64: missing native record", errors)
        self.assertIn("macos-x86_64: missing native record", errors)
        self.assertTrue(any("static caller" in error for error in errors))
        arm = dict(schema="gilt-platform-v1", target="macos-arm64", revision=revision,
                   builder="linux-x86_64", host="macos-arm64", execution="native",
                   rust_free=True, checks={"exe": dict(status="passed", sha256="3" * 64)})
        errors = mac.validate_macos([arm], revision, pins)
        for reason in ("builder", "macos-arm64/exe", "macos-arm64/dylib", "macos-x86_64"):
            self.assertTrue(any(reason in error for error in errors), errors)

    def test_missing_seed_tools_cannot_fall_back_to_an_installed_driver(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, PATH=tmp):
            (Path(tmp) / "gilt-driver").touch(mode=0o755)
            with self.assertRaisesRegex(FileNotFoundError, "z3"):
                mac.build_and_run(Path(tmp), "macos-arm64", {"revision": "a" * 40})

    def test_substituted_header_stops_before_loading(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            artifacts = []
            for name in ("libprogram.dylib", "program.h"):
                (out / name).write_bytes(b"fixture")
                artifacts.append(dict(path=name, target="macos-arm64", backend="llvm",
                                      sha256=hashlib.sha256(b"fixture").hexdigest()))
            (out / "build.json").write_text(json.dumps(dict(artifacts=artifacts)))
            (out / "program.h").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "program.h"):
                mac.check_consumer(out, "macos-arm64", "dylib", {})

    def test_rosetta_cannot_replace_an_intel_host(self):
        self.assertEqual(mac.execution_mode("macos-x86_64", "arm64", 0), "translated")
        self.assertEqual(mac.execution_mode("macos-x86_64", "x86_64", 1), "translated")
        self.assertEqual(mac.execution_mode("macos-arm64", "x86_64", 0), "cross-build")
        with self.assertRaisesRegex(ValueError, "translation"):
            mac.execution_mode("macos-x86_64", "x86_64", 2)

    def test_cross_build_cannot_supply_native_results(self):
        for target in ("macos-arm64", "macos-x86_64"):
            if platform.system() == "Darwin" and target == f"macos-{platform.machine()}":
                continue
            with self.subTest(target=target):
                result = subprocess.run(
                    [sys.executable, "scripts/retirement_macos.py", target],
                    capture_output=True, text=True, timeout=15)
                self.assertEqual(result.returncode, 1, result.stderr)
                report = json.loads(result.stdout)
                self.assertEqual(report["target"], target)
                if platform.system() == "Darwin":
                    self.assertIn(report["execution"], ("cross-build", "translated"))
                else:
                    self.assertEqual(report["execution"], "cross-build")
                self.assertEqual(report["checks"], {})
                self.assertNotIn("record", report)
                self.assertIn("static caller", report["blockers"][0])

    def test_signature_verification_is_required_before_arm_execution(self):
        for script in ("tests/macos_arm64.sh", "tests/macos_dylib.sh"):
            with self.subTest(script=script):
                result = subprocess.run(["/bin/bash", script, "absent"], env={"PATH": "/nonexistent"},
                                        capture_output=True, text=True, timeout=15)
                self.assertEqual(result.returncode, 1)
                self.assertIn("missing codesign for signature verification", result.stderr)
