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

    def test_full_discovery_requires_all_additional_cases(self):
        first = "test_self_host.SelfHost.test_executable_contracts"
        second = "test_self_host.SelfHost.test_executable_contract_targets"
        linux = [f"test_self_host.SelfHost.test_native_{case}" for case in
                 ("backend_refusals", "c_sharedlib", "llvm_sharedlib", "llvm_executable")]
        cli = [f"test_self_host.SelfHost.test_versioned_{case}" for case in
               ("build", "build_replay", "protected_build", "protected_review", "symbolic_scope",
                "proof_incomplete", "exhaustive_scope", "examples", "protected_dependencies",
                "protected_induction", "compatible_review", "pinned_review", "pinned_bindings",
                "pinned_constructor", "pinned_integer_types", "pinned_cycle", "pinned_induction")]
        report = dict(profile="full", revision="selected", selection=[first, second, *linux, *cli], skips=[])

        def discovery():
            return suite_retirement.discovery(Path(__file__), "selected", None, lambda *_: (report, []))

        self.assertEqual(discovery()["status"], "passed")
        report["skips"] = [{"id": second, "reason": "requires Wasm tools"}]
        self.assertEqual(discovery()["status"], "incomplete")
        self.assertIn(second, discovery()["reason"])
        report["skips"] = [{"id": linux[-1], "reason": "requires Linux x86-64 and Clang"}]
        self.assertIn(linux[-1], discovery()["reason"])
        report["skips"] = []
        report["selection"].remove(cli[0])
        self.assertIn(cli[0], discovery()["reason"])
        report["selection"] = [second, *linux, *cli]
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
