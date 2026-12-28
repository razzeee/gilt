import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("linux_notices.py").resolve()


class PackageWorkflow(unittest.TestCase):
    def test_no_artifact_transfer_without_review(self):
        workflow = (SCRIPT.parents[1] / ".github/workflows/package.yml").read_text()
        jobs = dict(re.findall(r"^  (\w+):\n(.*?)(?=^  \w+:|\Z)",
                               workflow.split("\njobs:\n")[1], re.M | re.S))
        guard = "if: inputs.review != ''"
        self.assertIn("    " + guard, jobs["compare"].split("    steps:")[0].splitlines())
        self.assertIn("    needs: [package, rebuild]", jobs["compare"].splitlines())
        self.assertEqual(workflow.count("actions/upload-artifact@"), 3)
        for job, directory in [("package", "first"), ("rebuild", "rebuilt"), ("compare", "first")]:
            with self.subTest(job=job):
                steps = jobs[job].split("\n      - ")
                upload, = [i for i, step in enumerate(steps) if "actions/upload-artifact@" in step]
                check = steps[upload - 1]
                if job != "compare":
                    self.assertIn("        " + guard, steps[upload].splitlines())
                    self.assertEqual(check.splitlines()[0], guard)
                self.assertIn("REVIEW: ${{ inputs.review }}", check)
                self.assertIn(f'run: python3 scripts/linux_notices.py check {directory}/*.tar.gz '
                              '/dev/stdin <<< "$REVIEW"', check)
                self.assertNotIn("continue-on-error", jobs[job])


class LinuxNotices(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.root = self.work / "candidate"
        self.archive = self.work / "candidate.tar.gz"
        (self.root / "bootstrap").mkdir(parents=True)
        (self.root / "bootstrap/runtime.c").touch()
        (self.root / "bootstrap/gilt").touch()
        (self.root / "gilt").touch()
        (self.root / "unions.gilt").touch()
        for name in ("gilt", "library", "builder", "testonly"):
            directory = self.work if name == "gilt" else self.work / name
            (directory / "src").mkdir(parents=True)
            (directory / "src/lib.rs").touch()
            (directory / "Cargo.toml").write_text(
                f'[package]\nname="{name}"\nversion="1.2.3"\nlicense="MIT OR Apache-2.0"\n'
            )
            for grant in ("LICENSE-MIT", "LICENSE-APACHE"):
                (directory / grant).write_text(f"fixture {name} {grant}")
        with (self.work / "Cargo.toml").open("a") as manifest:
            manifest.write('[dependencies]\nlibrary={path="library"}\n'
                           '[build-dependencies]\nbuilder={path="builder"}\n'
                           '[dev-dependencies]\ntestonly={path="testonly"}\n')
        (self.work / "library/NOTICE").write_text("fixture attribution")
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.work, check=True)

    def command(self, *args):
        return subprocess.run(
            [sys.executable, SCRIPT, *args], cwd=self.work,
            env=dict(os.environ, CARGO_NET_OFFLINE="true"), capture_output=True, text=True,
        )

    def write(self):
        result = self.command("write", self.root)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_inventory(self):
        self.write()
        report = json.loads((self.root / "licenses.txt").read_bytes())
        self.assertEqual(report["project"]["license"], "MIT OR Apache-2.0")
        self.assertEqual(report["source"], ["bootstrap/runtime.c", "unions.gilt"])
        self.assertEqual(report["tools"], ["bootstrap/gilt", "gilt"])
        self.assertEqual(report["linked"][0]["name"], "library")
        self.assertEqual(report["linked"][0]["version"], "1.2.3")
        self.assertEqual(report["linked"][0]["notices"]["NOTICE"], "fixture attribution")
        self.assertEqual(report["build_only"][0]["name"], "builder")
        self.assertNotIn("testonly", json.dumps(report))
        self.assertEqual(report["runtime"]["notice"], "COPYRIGHT-library.html")
        self.assertNotIn(str(self.work), json.dumps(report))

    def pack(self):
        with tarfile.open(self.archive, "w:gz") as archive:
            archive.add(self.root, arcname=self.root.name)
        return {
            "archive_sha256": hashlib.sha256(self.archive.read_bytes()).hexdigest(),
            "reviewer": "test fixture",
            "decision": "approved",
            "project_license": "MIT OR Apache-2.0",
            "unresolved": [],
        }

    def check(self, review, error=None):
        record = self.work / "review.json"
        record.write_text(json.dumps(review))
        result = self.command("check", self.archive, record)
        if error is None:
            self.assertEqual(result.returncode, 0, result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr)

    def test_project_declaration_alone_cannot_authorize_distribution(self):
        (self.work / "LICENSE-MIT").unlink()
        self.write()
        self.check(self.pack(), "LICENSE-MIT")

    def test_require_review_of_exact_archive_and_grant(self):
        self.write()
        review = self.pack()
        self.check(review)
        for field, value in [
            ("reviewer", " "), ("decision", "pending"), ("archive_sha256", "0" * 64),
            ("project_license", "MIT"), ("unresolved", ["runtime attribution"]),
        ]:
            with self.subTest(field=field):
                self.check(review | {field: value}, field)
        self.check({}, "reviewer")

    def test_removed_notices_fail_even_with_updated_digest(self):
        self.write()
        notices = self.root / "licenses.txt"
        report = json.loads(notices.read_bytes())
        del report["linked"][0]["notices"]["NOTICE"]
        notices.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
        self.check(self.pack(), "licenses.txt")
        self.write()
        (self.root / "COPYRIGHT-library.html").unlink()
        self.check(self.pack(), "COPYRIGHT-library.html")

    def test_no_dependency_grant_in_local_sources(self):
        for path in (self.work / "library").glob("LICENSE-*"):
            path.unlink()
        result = self.command("write", self.root)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("library", result.stderr)
