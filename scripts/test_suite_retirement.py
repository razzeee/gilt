import json
import os
import subprocess
import tempfile
import unittest


class Retirement(unittest.TestCase):
    def test_inventory_alone_cannot_qualify(self):
        with tempfile.TemporaryDirectory() as home:
            run = subprocess.run(["scripts/dev", "suite", "retirement"], capture_output=True, text=True,
                                 env=dict(HOME=home, CARGO_TARGET_DIR=home, PATH=os.environ["PATH"]))
        self.assertEqual(run.returncode, 1, run.stderr)
        report = json.loads(run.stdout)
        self.assertEqual(report["revision"], subprocess.check_output(
            ["git", "rev-parse", "HEAD"], text=True).strip())
        self.assertIn("verify [PATH] --jsonl", report["scope"]["commands"]["production"])
        results = report["requirements"]
        self.assertEqual(results["inventory"]["status"], "passed")
        self.assertEqual(results["parity"]["status"], "incomplete")
        for name in ("independent-regressions", "hosted-reproduction", "public-release",
                     "rust-free-replacement", "reference", "full", "candidate"):
            self.assertEqual(results[name]["status"], "missing")
        for system in ("linux", "macos", "windows"):
            for arch in ("arm64", "x86_64"):
                self.assertEqual(results[f"native/{system}-{arch}"]["status"], "missing")
