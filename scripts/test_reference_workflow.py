import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


WORKFLOWS = Path(__file__).resolve().parents[1] / ".github/workflows"


class ReferenceWorkflow(unittest.TestCase):
    def test_alpha_difference_requires_the_recorded_refusal(self):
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
            self.assertIn("unsupported exhaustive domain", result.stderr)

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
                        "bootstrap/generate.py target/debug/gilt --check", "unittest discover",
                        "scripts/check_reference.py target/debug/gilt"):
            self.assertIn(command, reference)
