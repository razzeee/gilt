from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


HERE = Path(__file__).resolve().parent
MODULES = ("test_package_trial", "test_trial_source", "test_trial_review",
           "test_reproduce_trial", "test_verify_release", "test_install_trial",
           "test_trial_host")


class ReleaseWorkflow(unittest.TestCase):
    def test_pushes_and_pull_requests_run_local_selection_read_only(self):
        ci = (HERE.parent / ".github/workflows/ci.yml").read_text()
        self.assertIn("on: [push, pull_request]", ci)
        self.assertIn("\n  release-fixtures:\n", ci)
        job = ci.split("\n  release-fixtures:\n")[1].split("\n  bootstrap:")[0]
        self.assertIn("contents: read", job)
        self.assertIn("persist-credentials: false", job)
        self.assertIn("scripts/dev python3 scripts/release_fixtures.py", job)
        self.assertNotRegex(job, r"upload|: write|secrets\.|gh release|continue-on-error")


class ReleaseFixtures(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.runner = shutil.copy(HERE / "release_fixtures.py", self.root)
        for module in MODULES:
            (self.root / f"{module}.py").write_text(
                "import unittest\nclass Fixture(unittest.TestCase):\n"
                "    def test_required(self): pass\n"
            )

    def run_fixtures(self):
        return subprocess.run([sys.executable, "-E", self.runner],
                              cwd=self.root, text=True, capture_output=True)

    def test_runs_all_groups_and_excludes_opt_in_build(self):
        with (self.root / "test_package_trial.py").open("a") as source:
            source.write("class TrialPackage(unittest.TestCase):\n"
                         "    def test_relocated_trial(self): self.fail('opt-in build')\n")
        result = self.run_fixtures()
        self.assertEqual(result.returncode, 0, result.stderr)
        for module in MODULES:
            self.assertIn(module, result.stderr)
        self.assertIn("Ran 7 tests", result.stderr)
        self.assertIn("opt-in", result.stderr)

    def test_missing_group(self):
        (self.root / "test_trial_review.py").unlink()
        result = self.run_fixtures()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("No module named 'test_trial_review'", result.stderr)

    def test_empty_group_or_selection(self):
        for modules in (["test_trial_host"], MODULES):
            with self.subTest(modules=modules):
                for module in modules:
                    (self.root / f"{module}.py").write_text("")
                result = self.run_fixtures()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"{modules[0]}: no required fixtures", result.stderr)

    def test_skipped_or_failed_case_names_the_test(self):
        for action in ("skipTest", "fail"):
            with self.subTest(action=action):
                (self.root / "test_install_trial.py").write_text(
                    "import unittest\nclass Install(unittest.TestCase):\n"
                    f"    def test_upgrade(self): self.{action}('missing archive')\n"
                )
                result = self.run_fixtures()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("test_upgrade", result.stderr)
                self.assertIn("missing archive", result.stderr)
