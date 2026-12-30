import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest

import trial_host


SCRIPT = Path(__file__).with_name("trial_host.py")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class TrialHost(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        work = Path(temp.name)
        self.archive = work / "gilt-1-x86_64-unknown-linux-gnu.tar.gz"
        self.archive.write_bytes(b"trial")
        self.manifest = Path(f"{self.archive}.json")
        self.manifest.write_text(json.dumps(dict(
            name="gilt", version="1", host="x86_64-unknown-linux-gnu", route="c",
            revision="a" * 40, archive_sha256=sha(self.archive),
            runtime=dict(glibc_min="2.44", glibc_required="2.38"))))
        self.source = work / "source.tar.gz"
        with tarfile.open(self.source, "w:gz") as tar:
            data = self.manifest.read_bytes()
            member = tarfile.TarInfo("gilt-1-source/trial.json")
            member.size = len(data)
            tar.addfile(member, io.BytesIO(data))
        self.command = [sys.executable, SCRIPT, self.archive, self.source,
                        "--manifest-sha256", sha(self.manifest), "--source-sha256", sha(self.source),
                        "--c-sha256", "c" * 64, "--direct-sha256", "d" * 64]

    def test_no_execution_cannot_qualify(self):
        for mode in ("cross-built", "unavailable", "emulated", "translated"):
            result = subprocess.run([*self.command, "--mode", mode], capture_output=True)
            self.assertEqual(result.returncode, 1, result.stderr)
            report = json.loads(result.stdout)
            self.assertIs(report["qualified"], False)
            self.assertEqual(report["mode"], mode)
            self.assertNotIn("glibc", report)
            self.assertEqual(report["glibc_min"], "2.44")
            self.assertEqual(report["glibc_required"], "2.38")
            self.assertEqual(report["checks"], {})
            self.assertEqual(report["archive_sha256"], sha(self.archive))

    def test_only_the_supported_minimum_can_qualify(self):
        runtime = json.loads(self.manifest.read_bytes())["runtime"]
        for version in ("2.38", "2.43", "2.44", "2.45"):
            self.assertEqual(trial_host.at_supported_minimum(runtime, f"glibc {version}"),
                             version == "2.44")

    def test_stale_inputs_stop_before_execution(self):
        for path, error in ((self.archive, b"archive"), (self.source, b"source"),
                            (self.manifest, b"manifest")):
            data = path.read_bytes()
            path.write_bytes(data + b" ")
            result = subprocess.run([*self.command, "--mode", "native"], capture_output=True)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn(error + b" SHA-256 mismatch", result.stderr)
            path.write_bytes(data)

    def test_source_for_another_manifest_is_rejected(self):
        self.manifest.write_bytes(self.manifest.read_bytes() + b"\n")
        result = subprocess.run([*self.command, "--manifest-sha256", sha(self.manifest),
                                 "--mode", "native"], capture_output=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn(b"source lock differs", result.stderr)


@unittest.skipUnless(os.environ.get("GILT_HOST_TRIAL"), "needs the reviewed private trial")
class InstalledTrial(unittest.TestCase):
    def test_native_run_needs_the_actual_floor(self):
        trial = Path(os.environ["GILT_HOST_TRIAL"]).resolve()
        source = Path(os.environ["GILT_HOST_SOURCE"]).resolve()
        result = subprocess.run([
            sys.executable, SCRIPT, trial, source, "--mode", "native", "--clean",
            "--manifest-sha256", "5ac4184cd505517309f6700efc46451c621271d4cf304e5b8c5656c31210bdc8",
            "--source-sha256", "98f017f524366cf391c85b31ce19a7c035c0c1d67766b8b048b536b486d9eae2",
            "--c-sha256", "d1f89ad5e53cd47f648b79970aa36dacaec58656e86a117e6afb10067d0b31c8",
            "--direct-sha256", "5a3ea0145db831a540f80d9e26b934c09b0a693d7d5d17b7b9108ba7a31df864",
        ], stdout=subprocess.PIPE)
        report = json.loads(result.stdout)
        floor = os.confstr("CS_GNU_LIBC_VERSION") == "glibc 2.44"
        self.assertNotIn("error", report)
        self.assertEqual(report["glibc"], os.confstr("CS_GNU_LIBC_VERSION"))
        self.assertEqual(report["glibc_min"], "2.44")
        runtime = json.loads(Path(f"{trial}.json").read_bytes())["runtime"]
        self.assertEqual(report["glibc_required"], runtime["glibc_required"])
        self.assertEqual(result.returncode, 0 if floor else 1, report)
        self.assertIs(report["qualified"], floor)
        self.assertEqual(report["checks"]["native"], "passed")
        self.assertEqual(report["checks"]["without"], ["as", "gcc", "ld", "sed", "sha256sum", "z3"])
        self.assertEqual(report["checks"]["stages"], report["expected_stages"])
