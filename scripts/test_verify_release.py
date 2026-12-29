import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


HERE = Path(__file__).resolve().parent
FIXTURE = HERE.parent / "tests/fixtures/release"


class OfflineRelease(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.directory = Path(work.name)
        self.archive = self.directory / "trial.tar.gz"
        self.archive.write_bytes(b"opaque trial")
        self.source = self.directory / "source.tar.gz"
        self.source.write_bytes(b"opaque source")
        self.manifest = Path(f"{self.archive}.json")
        self.manifest.write_text(json.dumps(dict(
            name="gilt", route="c", version="2026.12.0-alpha.1", revision="a" * 40,
            host="x86_64-unknown-linux-gnu",
            archive_sha256=hashlib.sha256(self.archive.read_bytes()).hexdigest())))
        self.options = dict(root=FIXTURE / "root.jsonl", bundle=FIXTURE / "bundle.json",
                            root_sha256="8d795cfa1a3acd025a21b52312c5eb0ead53d4396034ccd8c77e8f61620414b6",
                            publisher="test-owner", repository="test-owner/gilt",
                            workflow=".github/workflows/test.yml", revision="a" * 40,
                            version="2026.12.0-alpha.1", target="x86_64-unknown-linux-gnu")

    def verify(self, **changes):
        args = [sys.executable, HERE / "verify_release.py", self.archive, self.source]
        for key, value in (self.options | changes).items():
            args.extend(["--" + key.replace("_", "-"), value])
        return subprocess.run(args, capture_output=True, text=True)

    def test_authenticates_opaque_bytes(self):
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(hashlib.sha256(self.source.read_bytes()).hexdigest(), result.stdout)

    def test_requires_independent_identity(self):
        for key, value in dict(publisher="other", repository="test-owner/other",
                               workflow=".github/workflows/other.yml", revision="b" * 40,
                               version="2026.12.0-alpha.2", target="other").items():
            with self.subTest(key=key):
                result = self.verify(**{key: value})
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")

    def test_substituted_trust_file(self):
        root = self.directory / "root.jsonl"
        root.write_bytes(self.options["root"].read_bytes() * 2)
        result = self.verify(root=root)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("trust root SHA-256", result.stderr)

    def test_requires_bundle_and_all_subjects(self):
        for changes in (dict(bundle=self.directory / "missing"), dict(asset=self.source)):
            with self.subTest(changes=changes):
                self.assertNotEqual(self.verify(**changes).returncode, 0)
        self.source.unlink()
        self.assertNotEqual(self.verify().returncode, 0)

    def test_recomputed_checksums_cannot_replace_attestation(self):
        for path in (self.archive, self.manifest, self.source):
            with self.subTest(path=path):
                original = path.read_bytes()
                path.write_bytes(original + b" ")
                sha = hashlib.sha256(path.read_bytes()).hexdigest()
                (self.directory / "SHA256SUMS").write_text(f"{sha}  {path.name}\n")
                result = self.verify()
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")
                path.write_bytes(original)

    def test_rejects_bad_signature(self):
        bundle = self.directory / "bundle.json"
        data = json.loads(self.options["bundle"].read_bytes())
        signature = data["dsseEnvelope"]["signatures"][0]
        signature["sig"] = "AAAA" + signature["sig"][4:]
        bundle.write_text(json.dumps(data))
        self.assertNotEqual(self.verify(bundle=bundle).returncode, 0)
