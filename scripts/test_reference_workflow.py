import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import check_reference
import retirement_inventory


WORKFLOWS = Path(__file__).resolve().parents[1] / ".github/workflows"


class ReferenceWorkflow(unittest.TestCase):
    def test_failed_runtime_build_reports_compiler_stderr_locally(self):
        name = "runtime modules"
        steps = dict(check_reference.cases())[name]
        gates = {"production": {}, "installed": {}}
        with tempfile.TemporaryDirectory() as work:
            tool = Path(work) / "compiler"
            tool.write_text("#!/bin/sh\necho 'gilt: runtime module: web startup failed' >&2\nexit 2\n")
            tool.chmod(0o700)
            with self.assertRaises(ValueError) as failure:
                check_reference.compare_cases(tool, tool, [(name, steps)], gates=gates)
        self.assertIn("installed: runtime identity.gilt --emit module --out app: expected exit 0, actual exit 2; "
                      r"stderr: 'gilt: runtime module: web startup failed\n'", str(failure.exception))
        self.assertEqual(gates, {"production": {}, "installed": {}})

    def test_comparison_requires_reviewed_inputs(self):
        for groups in ([], [("boundary", [])]):
            with self.subTest(groups=groups), self.assertRaisesRegex(ValueError, "no reviewed"):
                check_reference.compare_cases(Path("reference"), Path("installed"), groups)

    def test_reference_requires_success_for_each_frozen_rust_case(self):
        report = retirement_inventory.inventory()
        default = """     Running tests/png.rs (target/debug/deps/png-abcd)
test pixelflut_client ... ignored
     Running tests/other.rs (target/debug/deps/other-abcd)
test pixelflut_client ... ok
     Running unittests src/lib.rs (target/debug/deps/gilt-abcd)
test symbolic::tests::symbolic_paths_include_every_concrete_byte_state ... ok
     Running tests/project.rs (target/debug/deps/project-abcd)
test prove::wrong_name ... ok
"""
        editor = """     Running tests/navigation.rs (target/debug/deps/navigation-abcd)
test formatting_uses_the_first_supported_position_encoding ... ok
"""
        with self.assertRaises(ValueError) as failure:
            retirement_inventory.qualify(report, default, "", editor)
        diagnostic = str(failure.exception)
        self.assertIn("ignored tests/png.rs:pixelflut_client", diagnostic)
        self.assertIn("src/lsp/recovery.rs:tail_measure_survives_an_edit", diagnostic)
        self.assertIn("tests/project/prove.rs:", diagnostic)
        self.assertIn("default required tests/navigation.rs:formatting_uses_the_first_supported_position_encoding",
                      diagnostic)
        self.assertNotIn("editor required tests/navigation.rs:formatting_uses_the_first_supported_position_encoding",
                         diagnostic)
        self.assertNotIn("symbolic_paths_include_every_concrete_byte_state", diagnostic)

    def test_workflow_requires_each_proof_result_without_timing(self):
        cases = ("base", "debit-refactor", "credit-refactor", "combined-refactor",
                 "rare-authorization-bypass", "rare-missing-debit", "rare-intermediate-overflow")
        rows = [dict(round=i, case=case, method=method,
                     accepted=method == "tests-and-baseline" or case in cases[:4])
                for i in range(3) for method in ("tests-and-baseline", "cold-proof", "session-proof")
                for case in cases]
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "results.json"
            for timing in ({}, {"elapsed_ms": None}, {"elapsed_ms": 10**9}):
                for replacement in ([rows[-1]], [], [dict(rows[-1], accepted=True)], [rows[-2]]):
                    with self.subTest(timing=timing, replacement=replacement):
                        results = [row | timing for row in rows[:-1] + replacement]
                        path.write_text(json.dumps({"measurements": results}))
                        result = subprocess.run(
                            [sys.executable, Path(__file__).with_name("check_workflow.py"), path],
                            text=True, capture_output=True)
                        if replacement == [rows[-1]]:
                            self.assertEqual(result.returncode, 0, result.stderr)
                        else:
                            self.assertEqual(result.returncode, 1, result.stderr)
                            self.assertIn("session-proof", result.stderr)

    def test_qualification_exercises_project_proof_and_executable_controls(self):
        name = "unsupported exhaustive domain"
        refusal, = dict(check_reference.cases())[name]
        self.assertIsNone(refusal.reference)
        self.assertEqual(refusal.stdout["diagnostics"][0]["code"], "verification-limit")
        with tempfile.TemporaryDirectory() as work:
            tool = Path(work) / "false-success"
            success = check_reference.workflows.exhaustive_report([("text", "verified", 1, 1)], [])
            tool.write_text("#!/bin/sh\necho '" + json.dumps(success) + "'\n")
            tool.chmod(0o700)
            with self.assertRaisesRegex(ValueError, "installed: .*expected exit 1, actual exit 0"):
                check_reference.compare_cases(tool, tool, [(name, [refusal])])
        steps = [step for _, group in check_reference.cases() for step in group]
        commands = [step.command for step in steps]
        self.assertIn("verify . --trusted-ref HEAD^ --json", commands)
        self.assertIn("test . --failed --jsonl", commands)
        self.assertIn("prove edit.gilt --baseline trusted.json --json", commands)
        self.assertIn("prove edit.gilt --modular --baseline trusted.json --json", commands)
        self.assertEqual({step.outcome for step in steps if hasattr(step, "outcome")},
                         {"fault", "translation", "invalid", "replay"})
        for backend in ("c", "direct"):
            self.assertTrue(any(f"--emit exe --backend {backend}" in command for command in commands))
            for mode in ("", " --verify --baseline reviewed.gilt"):
                self.assertIn(f"runtime successor.gilt{mode} --backend {backend} --out app", commands)
        self.assertIn("runtime inc.gilt --backend c --out app", commands)
        self.assertIn("build identity.gilt --baseline trusted.json --target wasm --emit module --out app", commands)
        self.assertIn("runtime identity.gilt --emit module --out app", commands)

    def test_exact_tagged_identity_parity_needs_no_exception(self):
        name = "check Option<u8> identity"
        steps = dict(check_reference.cases())[name][:1]
        with tempfile.TemporaryDirectory() as work, patch.object(check_reference, "cases", return_value=[(name, steps)]):
            reference = Path(work) / "reference"
            standalone = Path(work) / "standalone"
            for tool in (reference, standalone):
                tool.write_text("""#!/bin/sh
echo '{"schema_version":1,"evidence_kind":"exhaustive-verification","status":"passed","tests_passed":0,"diagnostics":[],"functions":[{"name":"opt","status":"verified","admitted_inputs":257,"total_inputs":257}]}'
""")
                tool.chmod(0o700)
            self.assertEqual(check_reference.compare(reference, standalone), (1, ()))
            standalone.write_text(standalone.read_text().replace("257", "256"))
            with self.assertRaisesRegex(ValueError, r"stdout.functions\[0\].admitted_inputs: expected 257, actual 256"):
                check_reference.compare(reference, standalone)

    def test_optional_bool_witnesses_preserve_boolean_payloads(self):
        steps = dict(check_reference.cases())["check Option<bool> identity"]
        rows = [step.stdout["diagnostics"][0]["counterexample"]["x"] for step in steps[2:]]
        self.assertEqual(rows, [{"case": "None", "payload": None},
                                {"case": "Some", "payload": False}, {"case": "Some", "payload": True}])
        step = steps[-1]
        report = {"argv": ["gilt", *step.command.split()], "exit": 1, "stderr": "",
                  "stdout": json.dumps(step.stdout)}
        self.assertTrue(check_reference.workflows.matches([report], [step]))
        report["stdout"] = report["stdout"].replace("true", "1")
        self.assertFalse(check_reference.workflows.matches([report], [step]))

    def test_optional_byte_witnesses_cover_each_input_once(self):
        steps = dict(check_reference.cases())["check Option<u8> identity"]
        rows = [issue["counterexample"]["x"] for step in steps[2:] for issue in step.stdout["diagnostics"]]
        self.assertEqual(rows, [{"case": "None", "payload": None}] +
                         [{"case": "Some", "payload": n} for n in range(256)])
        self.assertEqual(steps[1].stdout["diagnostics"][0]["counterexample"]["x"], rows[-1])
        reports = [{"argv": ["gilt", *s.command.split()], "exit": s.code, "stderr": "",
                    "stdout": json.dumps(s.stdout)} for s in steps]
        self.assertTrue(check_reference.workflows.matches(reports, steps))
        self.assertFalse(check_reference.workflows.matches(reports[:-1], steps))

    def test_comparison_requires_the_advertised_optional_byte_domain(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            script = Path(__file__).with_name("check_reference.py")
            inventory = root / "bootstrap/capabilities.json"
            inventory.parent.mkdir()
            inventory.write_text(json.dumps({"outcomes": {}}))
            for name in ("VERSION", "Cargo.toml", "Cargo.lock"):
                (root / name).write_bytes((WORKFLOWS.parents[1] / name).read_bytes())
            (root / "scripts").mkdir()
            copy = root / "scripts/check_reference.py"
            copy.write_bytes(script.read_bytes())
            command = [sys.executable, copy, "reference", "standalone"]
            result = subprocess.run(command, env=dict(os.environ, PYTHONPATH=str(script.parent)), cwd=root,
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn("Option<u8>", result.stderr)

    def test_shared_false_success_fails_the_reviewed_contract(self):
        with tempfile.TemporaryDirectory() as work:
            tools = [Path(work) / name for name in ("reference", "standalone")]
            for tool in tools:
                tool.write_text("""#!/bin/sh
echo '{"schema_version":1,"evidence_kind":"exhaustive-verification","status":"passed","tests_passed":1,"diagnostics":[],"functions":[{"name":"identity","status":"verified","admitted_inputs":256,"total_inputs":256}]}'
""")
                tool.chmod(0o700)
            result = subprocess.run([sys.executable, Path(__file__).with_name("check_reference.py"), *tools],
                                    text=True, capture_output=True)
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("byte witnesses", result.stderr)
            self.assertIn("production", result.stderr)
            self.assertIn("installed", result.stderr)
            self.assertIn("check input.gilt --json", result.stderr)
            self.assertIn("expected exit 1, actual exit 0", result.stderr)
            self.assertIn("stdout", result.stderr)

    def test_default_checks_use_the_seed_and_keep_rust_separate(self):
        ci = (WORKFLOWS / "ci.yml").read_text()
        self.assertIn("on: [push, pull_request]", ci)
        for command in ("scripts/dev smoke", "scripts/dev test"):
            self.assertIn(command, ci)
        for path in WORKFLOWS.glob("*.yml"):
            workflow = path.read_text()
            triggers = workflow.split("jobs:")[0]
            if "pull_request" in triggers or "push" in triggers and "native-builds" not in triggers:
                self.assertNotRegex(workflow, r"cargo (build|test|run)|rust-toolchain|scripts/dev compare")
            elif "native-builds" in triggers:
                self.assertNotIn("main", triggers)
        reference = (WORKFLOWS / "reference.yml").read_text()
        for command in ("workflow_dispatch:", "workflow_call:", "cargo fmt --check",
                        "cargo clippy --locked --all-targets -- -D warnings",
                        "cargo test --locked -- --include-ignored",
                        "--features editor --lib lsp::recovery", "--features editor --test navigation",
                        "scripts/retirement_inventory.py --qualify",
                        "bootstrap/generate.py target/debug/gilt --check", "unittest discover",
                        "scripts/check_reference.py target/debug/gilt", "scripts/check_workflow.py",
                        "scripts/modular_benchmark.py"):
            self.assertIn(command, reference)
