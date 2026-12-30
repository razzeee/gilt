import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

from scripts.test_self_host import SelfHost
from scripts.full_suite import reference_path


class Reference(SelfHost):
    comparison = None

    def test_reviewed_results(self):
        run = subprocess.run([sys.executable, "scripts/check_reference.py",
                              os.environ["GILT_REFERENCE"], self.tool],
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        comparison = json.loads(run.stdout)
        self.assertIs(type(comparison["cases"]), int)
        self.assertGreater(comparison["cases"], 0, "No reviewed reference comparisons ran")
        Reference.comparison = comparison


def select_compiler():
    target = Path(os.environ["CARGO_TARGET_DIR"])
    compiler = reference_path()
    if not compiler.is_file():
        raise ValueError("Missing reference compiler")
    compiler = compiler.resolve()
    if "GILT_REFERENCE" not in os.environ and not compiler.is_relative_to(target.resolve()):
        raise ValueError("Reference compiler is outside this worktree's build directory")
    try:
        version = subprocess.run([compiler, "--version"], capture_output=True, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        raise ValueError("Cannot run the reference compiler") from None
    expected = b"gilt " + Path("VERSION").read_bytes().rstrip(b"\n") + b"\n"
    if version.returncode or version.stdout != expected or version.stderr:
        raise ValueError("Reference compiler failed the --version check against VERSION")
    return compiler


def optional(test, reason):
    return (test.id() == "scripts.reference_suite.Reference.test_driver_previous_compiler"
            and reason == "requires a previous installation" and not os.getenv("GILT_PREVIOUS_COMPILER"))


def run(log, run_tests, benchmark):
    print("reference: requires GILT_REFERENCE or the worktree's cargo build --locked --bin gilt")
    print("Required checks: self-hosted compiler tests with Wasm and reviewed reference comparisons")
    try:
        compiler = select_compiler()
        required = {"test_standalone_version_matches_reference", "test_installed_comparison_retains_boundary_failure",
                    "test_shared_runtime_fault"}
        missing = required.difference(unittest.defaultTestLoader.getTestCaseNames(SelfHost))
        if missing:
            raise ValueError("Missing SelfHost comparisons: " + ", ".join(sorted(missing)))
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(Reference)
        if benchmark.exists():
            audits = unittest.defaultTestLoader.loadTestsFromName("scripts.test_assurance_audit")
            if not audits.countTestCases():
                raise ValueError("Missing assurance audit tests")
            suite.addTests(audits)
    except ValueError as error:
        print(f"reference: {error}", file=sys.stderr)
        return dict(run_tests(log, unittest.TestSuite()), tests="not run", preflight_error=str(error))
    os.environ["GILT_REFERENCE"] = str(compiler)
    os.environ["GILT_REQUIRE_WASM"] = "1"
    os.environ.pop("GILT_TRANSLATION_CHECKER", None)
    excluded = []
    if not benchmark.exists():
        excluded.append("Assurance audit: retained benchmark evidence unavailable")
        print("Excluded:", excluded[0])
    report = run_tests(log, suite, optional)
    if Reference.comparison is None:
        report["coverage"] = "failed"
    report["excluded"] = excluded
    report["comparison"] = Reference.comparison
    return report
