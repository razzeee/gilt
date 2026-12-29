import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(os.environ.get("GILT_TRIAL_ARCHIVE"), "requires a private trial")
class MatchingSource(unittest.TestCase):
    def setUp(self):
        self.trial = Path(os.environ["GILT_TRIAL_ARCHIVE"]).resolve()
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        archive = self.work / "source.tar.gz"
        subprocess.run([sys.executable, ROOT / "scripts/trial_source.py", self.trial, archive],
                       cwd=self.work, check=True)
        with tarfile.open(archive) as package:
            package.extractall(self.work, filter="data")
        self.source, = self.work.glob("gilt-*-source")

    def test_incomplete_source_fails_before_bootstrap(self):
        for name in ("bootstrap/compiler.in", "src/native_strings.h", "LICENSE", "trial.json"):
            with self.subTest(name=name):
                path = self.source / name
                missing = path.rename(self.work / "removed")
                result = subprocess.run([sys.executable, self.source / "scripts/rebuild_trial.py", self.trial],
                                        env={"PATH": ""}, cwd=self.work, text=True, capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(name, result.stderr)
                missing.rename(path)

    def test_offline_rebuild(self):
        raw = Path(f"{self.trial}.json").read_bytes()
        manifest = json.loads(raw)
        self.assertEqual((self.source / "trial.json").read_bytes(), raw)
        for name in set(manifest["inputs"]) | {"LICENSE", "bootstrap/compiler.in", "src/runtime.c"}:
            self.assertEqual((self.source / name).read_bytes(), (ROOT / name).read_bytes())
        self.assertIn("rebuild_trial.py", (self.source / "REBUILD.md").read_text())
        for root in (ROOT, self.source):
            result = subprocess.run([sys.executable, root / "scripts/rebuild_trial.py", self.trial],
                                    cwd=self.work, text=True, stdout=subprocess.PIPE, check=True)
            self.assertIn(manifest["entries"]["gilt"]["sha256"], result.stdout)
            for route in ("c", "direct"):
                self.assertIn(f"{route}: identical stages", result.stdout)
                self.assertIn(f"{route}: 15 solver checks and debit counterexample", result.stdout)
