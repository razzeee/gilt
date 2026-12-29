import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import textwrap
import unittest


WORKFLOW = (Path(__file__).resolve().parents[1] / ".github/workflows/package.yml").read_text()


def block(marker, workflow=WORKFLOW):
    body = workflow.split(marker + "\n", 1)[1]
    return textwrap.dedent(re.split(r"\n(?= {0,8}\S)", body, maxsplit=1)[0])


def job_body(job):
    return re.split(r"\n  \w+:\n", WORKFLOW.split(f"\n  {job}:\n")[1], maxsplit=1)[0]


class PackageWorkflow(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="package test ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.archive = self.root / "example.tar.gz"
        self.archive.write_bytes(b"abc")
        self.metadata = dict(revision="a" * 40, host="x86_64-unknown-linux-gnu",
                             rustc="rustc 1.101.0", cargo="cargo 1.101.0",
                             archive_sha256=hashlib.sha256(b"abc").hexdigest())
        self.manifest = self.root / "example.tar.gz.json"
        self.manifest.write_text(json.dumps(self.metadata))

    def test_report_before_review(self):
        for job, package, directory in [("package", "first", "first"), ("rebuild", "dist", "rebuilt")]:
            body = job_body(job)
            following = body.split(f"bash scripts/package-linux.sh {package}\n")[1]
            step = following.split("      - ")[1]
            self.assertIn("id: report", step)
            self.assertNotIn("if:", step)
            self.assertIn(f"DIST: {directory}", body)
        output = self.root / "outputs"
        summary = self.root / "summary"
        env = dict(os.environ, GITHUB_OUTPUT=str(output), GITHUB_STEP_SUMMARY=str(summary),
                   DIST=str(self.root), GITHUB_SHA=self.metadata["revision"])
        script = block("run: &report |")
        result = subprocess.run(["python3", "-c", script], env=env, text=True,
                                capture_output=True, check=True)
        expected = dict(self.metadata, manifest_sha256=hashlib.sha256(self.manifest.read_bytes()).hexdigest(),
                        archive_bytes=3, manifest_bytes=self.manifest.stat().st_size)
        for key, value in expected.items():
            self.assertIn(f"{key}={value}", result.stdout.splitlines())
            self.assertIn(f"{key}={value}", summary.read_text().splitlines())
        self.assertEqual(dict(line.split("=", 1) for line in output.read_text().splitlines()),
                         {k: v for k, v in expected.items() if k.endswith("_sha256")})
        for change in (dict(GITHUB_SHA="b" * 40), {}):
            if not change:
                self.archive.write_bytes(b"abd")
            failure = subprocess.run(["python3", "-c", script], env=env | change, capture_output=True)
            self.assertNotEqual(failure.returncode, 0)

    def test_manifest_review_covers_the_file_to_upload(self):
        for job, directory, review in (("package", "first", "inputs.review"),
                                       ("rebuild", "rebuilt", "inputs.rebuild_review || inputs.review"),
                                       ("compare", "first", "inputs.review")):
            body = job_body(job)
            check, = [step for step in body.split("\n      - ") if "check_manifest" in step]
            self.assertIn(f"DIST: {directory}", check)
            self.assertIn("REVIEW: ${{ " + review + " }}", check)
            self.assertLess(body.index(check), body.index("actions/upload-artifact"))
        script = block("run: &check_manifest |")
        digest = hashlib.sha256(self.manifest.read_bytes()).hexdigest()

        def check(review):
            env = dict(os.environ, DIST=str(self.root), REVIEW=json.dumps(review))
            return subprocess.run(["python3", "-c", script], env=env, capture_output=True)

        self.assertNotEqual(check({}).returncode, 0)
        self.assertNotEqual(check(dict(manifest_sha256="0" * 64)).returncode, 0)
        review = dict(manifest_sha256=digest)
        self.assertEqual(check(review).returncode, 0)
        extra = self.root / "example.tar.gz.backup"
        extra.touch()
        self.assertNotEqual(check(review).returncode, 0)
        extra.unlink()
        self.manifest.write_bytes(self.manifest.read_bytes() + b"\n")
        self.assertNotEqual(check(review).returncode, 0)

    def test_digest_agreement_without_transfers(self):
        body = job_body("agreement")
        self.assertIn("needs: [package, rebuild]", body)
        self.assertNotIn("inputs.", body)
        self.assertNotIn("uses:", body)
        env = {}
        for job in ("package", "rebuild"):
            for kind, digest in (("archive", "1" * 64), ("manifest", "2" * 64)):
                key = f"{job}_{kind}".upper()
                env[key] = digest
                self.assertIn(f"{key}: ${{{{ needs.{job}.outputs.{kind}_sha256 }}}}", body)
        script = block("run: |", body)

        def check(values):
            return subprocess.run(["python3", "-c", script], env=os.environ | values,
                                  text=True, capture_output=True)

        result = check(env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("byte", result.stdout.lower())
        for key in env:
            with self.subTest(key=key):
                self.assertNotEqual(check(env | {key: "3" * 64}).returncode, 0)
        for invalid in ("", "x" * 64, "1234"):
            self.assertNotEqual(check(dict.fromkeys(env, invalid)).returncode, 0)
