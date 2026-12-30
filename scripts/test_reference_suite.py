import hashlib
import json
from pathlib import Path
import shutil
import unittest

from scripts import test_dev


COMPILER = 'if [ "$1" = --version ]; then echo gilt 2026.1.0; else echo 42; fi'


class ReferenceSuite(unittest.TestCase):
    def setUp(self):
        fixture = test_dev.Dev()
        self.addCleanup(fixture.doCleanups)
        fixture.setUp()
        self.fixture = fixture
        self.tree = fixture.linked
        self.scripts = self.tree / "scripts"
        for name in ("suite.py", "full_suite.py", "reference_suite.py"):
            shutil.copy2(Path(__file__).with_name(name), self.scripts)
        (self.tree / "VERSION").write_text("2026.1.0\n")
        self.target = Path(fixture.dev(self.tree, "printenv", "CARGO_TARGET_DIR").stdout.strip())
        self.local = self.target / "debug/gilt"
        self.local.parent.mkdir()
        (self.scripts / "test_self_host.py").write_text("""
import unittest
class SelfHost(unittest.TestCase):
    tool = "gilt-driver"
    @unittest.skip("requires a previous installation")
    def test_driver_previous_compiler(self):
        pass
    def test_standalone_version_matches_reference(self):
        pass
    def test_installed_comparison_retains_boundary_failure(self):
        pass
    def test_shared_runtime_fault(self):
        pass
""")
        (self.scripts / "check_reference.py").write_text("""
import json, subprocess, sys
if sys.argv[2] != "gilt-driver" or subprocess.run([sys.argv[1], "compare"], capture_output=True).stdout != b"42\\n":
    sys.exit("incorrect result")
print(json.dumps(dict(version="2026.1.0", cases=3, differences=[])))
""")

    def run_reference(self, expected):
        output = self.target / "verification"
        before = set(output.glob("*/summary.json"))
        run = self.fixture.dev(self.tree, "suite", "reference", check=False)
        self.assertEqual(run.returncode, expected, run)
        path, = set(output.glob("*/summary.json")) - before
        report = json.loads(path.read_text())
        self.assertEqual(report["profile"], "reference")
        return run, report

    def test_missing_local_compiler_never_uses_main_build(self):
        other = self.fixture.root / "build/debug/gilt"
        other.parent.mkdir(parents=True)
        self.fixture.executable(other, "echo gilt 2026.1.0")
        run, report = self.run_reference(1)
        self.assertIn("GILT_REFERENCE", run.stdout)
        self.assertIsNone(report["inputs"]["reference"])
        self.assertEqual(report["tests"], "not run")
        self.assertIn("Missing reference compiler", report["preflight_error"])
        self.assertEqual(report["coverage"], "failed")
        self.assertEqual(report["selection"], [])
        self.local.symlink_to(other)
        _, report = self.run_reference(1)
        self.assertEqual(report["selection"], [])

    def test_bad_override_blocks_comparisons_even_with_local_build(self):
        self.fixture.executable(self.local, "echo gilt 2026.1.0")
        chosen = self.fixture.root / "private compiler"
        self.fixture.env["GILT_REFERENCE"] = str(chosen)
        for body in (None, "exit 4", "exit 0", "echo gilt 2025.9.9"):
            with self.subTest(body=body):
                if body:
                    self.fixture.executable(chosen, body)
                run, report = self.run_reference(1)
                self.assertEqual(report["selection"], [])
                self.assertEqual(report["coverage"], "failed")
                self.assertIn("GILT_REFERENCE", run.stdout)
                self.assertNotIn(str(chosen), run.stdout + run.stderr + json.dumps(report))

    def test_local_and_explicit_comparisons(self):
        self.fixture.executable(self.local, COMPILER)
        run, report = self.run_reference(0)
        self.assertIn("reviewed", run.stdout)
        self.assertIn("Reference.test_driver_previous_compiler: requires a previous installation", run.stdout)
        self.assertEqual(report["inputs"]["reference"], hashlib.sha256(self.local.read_bytes()).hexdigest())
        self.assertEqual(report["comparison"]["cases"], 3)
        self.assertTrue(any(name.endswith(".test_standalone_version_matches_reference")
                            for name in report["selection"]))
        chosen = self.fixture.executable(self.fixture.root / "private compiler", COMPILER + "\nexit 0")
        self.fixture.env["GILT_REFERENCE"] = str(chosen)
        self.fixture.executable(self.local, "exit 1")
        _, report = self.run_reference(0)
        self.assertEqual(report["inputs"]["reference"], hashlib.sha256(chosen.read_bytes()).hexdigest())
        self.assertNotIn(str(chosen), json.dumps(report))

    def test_required_skip_cannot_use_optional_reason(self):
        self.fixture.executable(self.local, COMPILER)
        host = self.scripts / "test_self_host.py"
        host.write_text(host.read_text().replace("    def test_standalone", """
    @unittest.skip("requires a previous installation")
    def test_standalone"""))
        run, report = self.run_reference(1)
        self.assertEqual(report["coverage"], "failed")
        name, = report["unexpected_skips"]
        self.assertTrue(name.endswith(".test_standalone_version_matches_reference"))
        self.assertIn("retained benchmark evidence", run.stdout)
        self.assertIn("retained benchmark evidence", str(report["excluded"]))

    def test_incorrect_or_empty_reviewed_results_fail(self):
        self.fixture.executable(self.local, COMPILER.replace("42", "41"))
        _, report = self.run_reference(1)
        self.assertEqual(report["tests"], "failed")
        self.assertTrue(report["failures"][0].endswith(".test_reviewed_results"))
        self.fixture.executable(self.local, COMPILER)
        checker = self.scripts / "check_reference.py"
        checker.write_text(checker.read_text().replace("cases=3", "cases=0"))
        _, report = self.run_reference(1)
        self.assertEqual(report["coverage"], "failed")

    def test_missing_shared_fault_blocks_reference_coverage(self):
        self.fixture.executable(self.local, COMPILER)
        host = self.scripts / "test_self_host.py"
        host.write_text(host.read_text().replace("test_shared_runtime_fault", "unselected"))
        _, report = self.run_reference(1)
        self.assertIn("test_shared_runtime_fault", report["preflight_error"])

    def test_reviewed_results_alone_cannot_replace_self_host_comparisons(self):
        self.fixture.executable(self.local, COMPILER)
        (self.scripts / "test_self_host.py").write_text("""
import unittest
class SelfHost(unittest.TestCase):
    tool = "gilt-driver"
""")
        _, report = self.run_reference(1)
        self.assertEqual(report["coverage"], "failed")
        self.assertIn("SelfHost", report["preflight_error"])
