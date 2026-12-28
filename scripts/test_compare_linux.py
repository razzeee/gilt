import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest


class CompareLinux(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.first = Path(work.name) / "first build" / "gilt.tar.gz"
        self.second = Path(work.name) / "second build" / "gilt.tar.gz"
        self.package(self.first)

    def package(self, path, timestamp=0):
        path.parent.mkdir()
        with tarfile.open(path, "w:gz") as archive:
            for name in ("gilt", "bootstrap/compiler.gilt", "bootstrap/scan.gilt"):
                info = tarfile.TarInfo(name)
                info.size = 1
                if name.startswith("bootstrap/"):
                    info.mtime = timestamp
                archive.addfile(info, io.BytesIO(b"x"))
        manifest = {"revision": "abc", "archive_sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
        Path(f"{path}.json").write_text(json.dumps(manifest))

    def compare(self, *args):
        return subprocess.run(
            [sys.executable, Path(__file__).with_name("compare_linux.py"),
             self.first, self.second, *args], capture_output=True, text=True,
        )

    def test_first_changed_timestamp(self):
        self.package(self.second, timestamp=1)
        result = self.compare()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("bootstrap/compiler.gilt: mtime", result.stderr)
        self.assertNotIn("scan.gilt", result.stderr)

    def test_revision_must_match_even_for_identical_payloads(self):
        shutil.copytree(self.first.parent, self.second.parent)
        path = Path(f"{self.second}.json")
        manifest = json.loads(path.read_bytes())
        manifest["revision"] = "def"
        path.write_text(json.dumps(manifest))
        result = self.compare()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("revision mismatch", result.stderr)

    def test_external_attestations_are_separate(self):
        shutil.copytree(self.first.parent, self.second.parent)
        left, right = self.first.parent / "statement", self.second.parent / "statement"
        left.write_text("first builder")
        right.write_text("second builder")
        result = self.compare("--attestations", left, right)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("External attestations differ", result.stdout)
        self.assertIn(hashlib.sha256(self.first.read_bytes()).hexdigest(), result.stdout)
