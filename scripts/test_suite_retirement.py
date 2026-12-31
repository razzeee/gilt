import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from scripts import suite_retirement


class Retirement(unittest.TestCase):
    def test_freeze_blocks_even_when_other_requirements_pass(self):
        passed = {"status": "passed"}
        report = suite_retirement.decision(dict(reference=passed, parity=passed, freeze=passed))
        self.assertFalse(report["ready"])
        freeze = report["requirements"]["freeze"]
        self.assertEqual(freeze["status"], "incomplete")
        self.assertIn("697981857a3675f7e191db706c247b02b1979aa5", freeze["reason"])

    def test_full_discovery_requires_both_executable_contract_cases(self):
        first = "test_self_host.SelfHost.test_executable_contracts"
        second = "test_self_host.SelfHost.test_executable_contract_targets"
        report = dict(profile="full", revision="selected", selection=[first, second], skips=[])

        def discovery():
            return suite_retirement.discovery(Path(__file__), "selected", None, lambda *_: (report, []))

        self.assertEqual(discovery()["status"], "passed")
        report["skips"] = [{"id": second, "reason": "requires Wasm tools"}]
        self.assertEqual(discovery()["status"], "incomplete")
        self.assertIn(second, discovery()["reason"])
        report["skips"] = []
        report["selection"] = [second]
        self.assertIn(first, discovery()["reason"])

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
        self.assertFalse(report["ready"])
        self.assertEqual(report["scope"]["freeze"]["status"], "unresolved")
        self.assertEqual(results["freeze"]["status"], "incomplete")
        self.assertEqual(results["inventory"]["status"], "passed")
        self.assertEqual(results["parity"]["status"], "incomplete")
        for name in ("independent-regressions", "hosted-reproduction", "public-release",
                     "rust-free-replacement", "reference", "full", "candidate"):
            self.assertEqual(results[name]["status"], "missing")
        for system in ("linux", "macos", "windows"):
            for arch in ("arm64", "x86_64"):
                self.assertEqual(results[f"native/{system}-{arch}"]["status"], "missing")
