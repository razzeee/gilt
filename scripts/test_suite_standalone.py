import json
from pathlib import Path
import shutil
import unittest

from scripts import test_dev, test_release_fixtures


class Standalone(unittest.TestCase):
    def setUp(self):
        self.checkout = test_dev.Dev()
        self.addCleanup(self.checkout.doCleanups)
        self.checkout.setUp()
        self.checkout.install_tools()
        for tool in ("gh", "ssh-keygen"):
            self.checkout.executable(self.checkout.root / tool, "exit 0")
        tree = self.checkout.linked
        self.scripts = tree / "scripts"
        self.output = self.checkout.suite_fixture(tree, "    def test_seed(self): pass\n")
        for name in ("suite_standalone.py", "release_fixtures.py"):
            shutil.copy2(Path(__file__).with_name(name), self.scripts)
        (self.scripts / "check-bootstrap.sh").write_text(
            'test "$1" = --list && echo scripts.test_sample\n')
        (self.scripts / "smoke.py").write_text("print('smoke')\n")
        (tree / "bootstrap").mkdir()
        (tree / "bootstrap/generate.py").write_text(
            "import sys\nassert sys.argv[1:] == ['--from-c-seed', '--check']\n")
        for module in (*test_release_fixtures.MODULES, "test_reference_workflow",
                       "test_release_policy", "test_release_fixtures"):
            (self.scripts / f"{module}.py").write_text(
                "import unittest\nclass Case(unittest.TestCase):\n    def test_required(self): pass\n")

    def profile(self, status):
        run = self.checkout.dev(self.checkout.linked, "suite", "standalone", check=False)
        self.assertEqual(run.returncode, status, run)
        path, = self.output.glob("standalone-*/summary.json")
        return run.stdout, json.loads(path.read_text())

    def test_required_checks_and_exclusions(self):
        self.checkout.env["GILT_REFERENCE"] = str(self.checkout.root / "missing")
        with (self.scripts / "test_package_trial.py").open("a") as source:
            source.write("class TrialPackage(unittest.TestCase):\n"
                         "    def test_relocated_trial(self): self.fail('opt-in')\n")
        output, report = self.profile(0)
        self.assertTrue({"reference", "benchmark", "byteorder"}.isdisjoint(report["inputs"]))
        self.assertTrue({"rustc", "cargo"}.isdisjoint(report["tools"]))
        for module in test_release_fixtures.MODULES:
            self.assertIn(f"{module}.Case.test_required", report["selection"])
        self.assertIn("scripts.test_sample.Sample.test_seed", report["selection"])
        self.assertIn("smoke", report["selection"])
        self.assertIn("bootstrap/generate.py", report["selection"])
        self.assertIn("test_package_trial.TrialPackage.test_relocated_trial", report["excluded"])
        self.assertIn("reference", output)
        self.assertIn("qualification", output)
        for tool in ("grep", "chmod", "sha256sum", "touch"):
            self.assertIn(tool, output)
        self.assertEqual(report["skips"], [])

    def test_removed_group(self):
        with (self.scripts / "release_fixtures.py").open("a") as source:
            source.write("\ndel GROUPS['installation']\n")
        output, report = self.profile(1)
        self.assertIn("installation", report["missing_groups"])
        self.assertIn("installation", output)

    def test_empty_group(self):
        (self.scripts / "test_trial_host.py").write_text("")
        output, report = self.profile(1)
        self.assertIn("host qualification", report["missing_groups"])
        self.assertIn("host qualification", output)

    def test_empty_bootstrap(self):
        (self.scripts / "check-bootstrap.sh").write_text("exit 0\n")
        output, report = self.profile(1)
        self.assertIn("bootstrap", report["missing_groups"])
        self.assertEqual(report["coverage"], "failed")

    def test_skip(self):
        (self.scripts / "test_install_trial.py").write_text(
            "import unittest\nclass Case(unittest.TestCase):\n"
            "    def test_upgrade(self): self.skipTest('missing archive')\n")
        output, report = self.profile(1)
        name = "test_install_trial.Case.test_upgrade"
        self.assertEqual(report["skips"], [{"id": name, "reason": "missing archive"}])
        self.assertEqual(report["unexpected_skips"], [name])
        self.assertIn("missing archive", output)

    def test_failure(self):
        (self.scripts / "test_sample.py").write_text(
            "import unittest\nclass Sample(unittest.TestCase):\n"
            "    def test_seed(self): self.fail('bad build')\n")
        output, report = self.profile(1)
        self.assertEqual(report["failures"], ["scripts.test_sample.Sample.test_seed"])
        self.assertIn("scripts.test_sample.Sample.test_seed", output)
