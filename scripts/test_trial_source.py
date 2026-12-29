import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import trial_source
import rebuild_trial


ROOT = Path(__file__).resolve().parents[1]


class TrialChecks(unittest.TestCase):
    def test_rebuild_refuses_conflicting_counts(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            driver = root / "gilt-driver"
            for samples, proof in (("examples passed: 70", "passed: 15 solver checks"),
                                   ("examples passed: 7", "failed\\npassed: 15 solver checks")):
                driver.write_text(f"""#!/bin/sh
case "$1" in
    samples) printf '{samples}\\n' ;;
    prove) printf '{proof}\\n' ;;
esac
""")
                driver.chmod(0o700)
                with self.assertRaisesRegex(ValueError, "unexpected transfer results|incomplete transfer proof"):
                    rebuild_trial.check_transfer(root, root, os.environ)

    def test_scanner_summary_must_be_the_only_output(self):
        for extra in ("print('failed')", "print('failed', file=sys.stderr)"):
            command = [sys.executable, "-c", f"import sys; print('passed: 16 solver checks'); {extra}"]
            with self.assertRaisesRegex(ValueError, "scanner proof"):
                rebuild_trial.check_summary(command, ROOT, os.environ, "passed: 16 solver checks", "scanner proof")

    def test_nested_notice_blocks_source_archive(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            notice = root / "bootstrap/vendor/NOTICE.txt"
            notice.parent.mkdir(parents=True)
            notice.write_text("Review required")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            revision = subprocess.check_output(["git", "write-tree"], cwd=root, text=True).strip()
            trial = root / "trial.tar.gz"
            trial.touch()
            inputs = dict.fromkeys(trial_source.INPUTS, "0" * 64)
            inputs["LICENSE"] = trial_source.GPL3_SHA256
            Path(f"{trial}.json").write_bytes(trial_source.encode(dict(
                revision=revision, route="c", host=trial_source.HOST, inputs=inputs,
                archive_sha256=trial_source.digest(trial))))
            with patch.object(trial_source, "ROOT", root), self.assertRaisesRegex(ValueError, "NOTICE.txt"):
                trial_source.sources(trial)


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

    def test_conflicting_floor_fails_before_bootstrap(self):
        trial = self.work / self.trial.name
        trial.write_bytes(self.trial.read_bytes())
        manifest = json.loads(Path(f"{self.trial}.json").read_bytes())
        manifest["capabilities"]["host"] = "GNU/Linux x86-64, glibc 2.17 or later"
        Path(f"{trial}.json").write_bytes(trial_source.encode(manifest))
        with self.assertRaisesRegex(ValueError, "runtime floor"):
            rebuild_trial.validate(trial)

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
