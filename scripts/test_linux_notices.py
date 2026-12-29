import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import unittest


SCRIPT = Path(__file__).with_name("linux_notices.py").resolve()


class PackageWorkflow(unittest.TestCase):
    def setUp(self):
        self.workflow = (SCRIPT.parents[1] / ".github/workflows/package.yml").read_text()
        self.jobs = {}
        for job, body in re.findall(r"^  (\w+):\n(.*?)(?=^  \w+:|\Z)",
                                    self.workflow.partition("\njobs:\n")[2], re.M | re.S):
            header, *steps = body.split("\n      - ")
            self.jobs[job] = header.splitlines(), steps

    def test_separately_reviewed_rebuild_is_compared_before_release(self):
        self.assertIn("      rebuild_review:", self.workflow.splitlines())
        _, steps = self.jobs["compare"]
        compare, = [i for i, step in enumerate(steps)
                    if step.strip() == "run: python3 scripts/compare_linux.py first/*.tar.gz rebuilt/*.tar.gz"]
        self.assertIn("REVIEW: ${{ inputs.review }}", steps[compare + 1])
        self.assertIn("actions/upload-artifact@", steps[compare + 2])

    def test_no_artifact_transfer_without_review(self):
        guard = "if: inputs.review != ''"
        header, _ = self.jobs["compare"]
        self.assertIn("    " + guard, header)
        self.assertIn("    needs: [package, rebuild]", header)
        self.assertEqual(self.workflow.count("actions/upload-artifact@"), 3)
        self.assertNotIn("continue-on-error", self.workflow)
        for job, directory in [("package", "first"), ("rebuild", "rebuilt"), ("compare", "first")]:
            with self.subTest(job=job):
                _, steps = self.jobs[job]
                upload, = [i for i, step in enumerate(steps) if "actions/upload-artifact@" in step]
                check = steps[upload - 1]
                if job != "compare":
                    self.assertIn("        " + guard, steps[upload].splitlines())
                    self.assertEqual(check.splitlines()[0], guard)
                review = "inputs.rebuild_review || inputs.review" if job == "rebuild" else "inputs.review"
                self.assertIn("REVIEW: ${{ " + review + " }}", check)
                self.assertIn(f'run: python3 scripts/linux_notices.py check {directory}/*.tar.gz '
                              '/dev/stdin <<< "$REVIEW"', check)


class ProjectLicense(unittest.TestCase):
    def test_project_license(self):
        repo = SCRIPT.parents[1]
        package = tomllib.loads((repo / "Cargo.toml").read_text())["package"]
        self.assertEqual(package["license"], "GPL-3.0-only")
        self.assertEqual(hashlib.sha256((repo / "LICENSE").read_bytes()).hexdigest(),
                         "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986")


class LinuxNotices(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.root = self.work / "candidate"
        self.archive = self.work / "candidate.tar.gz"
        self.manifest = Path(f"{self.archive}.json")
        (self.root / "bootstrap").mkdir(parents=True)
        (self.root / "bootstrap/runtime.c").touch()
        (self.root / "bootstrap/gilt").touch()
        (self.root / "gilt").touch()
        (self.root / "unions.gilt").touch()
        for name in ("gilt", "library", "builder", "testonly"):
            directory = self.work if name == "gilt" else self.work / name
            (directory / "src").mkdir(parents=True)
            (directory / "src/lib.rs").touch()
            terms = "GPL-3.0-only" if name == "gilt" else "MIT OR Apache-2.0"
            (directory / "Cargo.toml").write_text(
                f'[package]\nname="{name}"\nversion="1.2.3"\nlicense="{terms}"\n'
            )
            if name == "gilt":
                (directory / "LICENSE").write_bytes((SCRIPT.parents[1] / "LICENSE").read_bytes())
            else:
                for grant in ("LICENSE-MIT", "LICENSE-APACHE"):
                    (directory / grant).write_text(f"fixture {name} {grant}")
        with (self.work / "Cargo.toml").open("a") as manifest:
            manifest.write('[dependencies]\nlibrary={path="library"}\n'
                           '[build-dependencies]\nbuilder={path="builder"}\n'
                           '[dev-dependencies]\ntestonly={path="testonly"}\n')
        (self.work / "library/NOTICE").write_text("fixture attribution")
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.work, check=True)
        self.git("init", "-q")
        self.git("add", "Cargo.toml", "LICENSE")
        self.commit()

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.work, check=True)

    def commit(self):
        self.git("-c", "user.name=fixture", "-c", "user.email=fixture@example.invalid",
                 "commit", "--no-gpg-sign", "-qm", "Fixture")

    def test_only_committed_project_notices_can_enter_archive(self):
        self.git("rm", "--cached", "-q", "LICENSE")
        self.commit()
        (self.work / "dist").mkdir()
        result = self.command("write", self.root)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("LICENSE", result.stderr)

    def test_local_changes_cannot_replace_committed_notices(self):
        grant = self.work / "LICENSE"
        original = grant.read_text()
        grant.write_text("changed")
        self.git("add", grant)
        self.write()
        report = json.loads((self.root / "licenses.txt").read_bytes())
        self.assertEqual(report["project"]["notices"]["LICENSE"], original)
        self.assertEqual((self.root / "LICENSE").read_text(), original)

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
        self.assertEqual(report["project"]["license"], "GPL-3.0-only")
        self.assertEqual(report["linked"][0]["license"], "MIT OR Apache-2.0")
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
        archive_digest = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        self.manifest.write_text(json.dumps({"archive_sha256": archive_digest}))
        return {
            "archive_sha256": archive_digest,
            "manifest_sha256": hashlib.sha256(self.manifest.read_bytes()).hexdigest(),
            "reviewer": "test fixture",
            "decision": "approved",
            "project_license": "GPL-3.0-only",
            "unresolved": [],
        }

    def check(self, review, error=None):
        record = self.work / "review.json"
        record.write_text(review if isinstance(review, str) else json.dumps(review))
        result = self.command("check", self.archive, record)
        if error is None:
            self.assertEqual(result.returncode, 0, result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr)

    def test_project_declaration_alone_cannot_authorize_distribution(self):
        self.write()
        review = self.pack()
        grant = self.work / "LICENSE"
        original = grant.read_bytes()
        for replacement in (b"", original[:-1], original + b"exception\n"):
            with self.subTest(size=len(replacement)):
                grant.write_bytes(replacement)
                self.git("add", grant)
                self.commit()
                result = self.command("write", self.root)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("LICENSE", result.stderr)
                self.check(review, "LICENSE")
        self.git("rm", "-q", "LICENSE")
        self.commit()
        self.check(review, "LICENSE")

    def test_exact_project_declaration_required(self):
        self.write()
        review = self.pack()
        manifest = self.work / "Cargo.toml"
        original = manifest.read_text()
        for terms in ("GPL-3.0-or-later", "MIT OR Apache-2.0"):
            with self.subTest(terms=terms):
                manifest.write_text(original.replace("GPL-3.0-only", terms))
                self.git("add", manifest)
                self.commit()
                result = self.command("write", self.root)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("GPL-3.0-only", result.stderr)
                self.check(review, "GPL-3.0-only")
        manifest.write_text(original)
        self.check(review, "GPL-3.0-only")

    def test_require_review_of_exact_archive_and_grant(self):
        self.write()
        review = self.pack()
        self.check(review)
        for field, value in [
            ("reviewer", " "), ("decision", "pending"), ("archive_sha256", "0" * 64),
            ("project_license", "MIT"), ("project_license", "MIT OR Apache-2.0"),
            ("unresolved", ["runtime attribution"]),
        ]:
            with self.subTest(field=field):
                self.check(review | {field: value}, field)
        self.check({}, "reviewer")

    def test_review_requires_exact_manifest_for_archive(self):
        self.write()
        review = self.pack()
        self.check(review)
        digest = review.pop("manifest_sha256")
        self.check(review, "manifest_sha256")
        review["manifest_sha256"] = digest
        self.manifest.write_bytes(self.manifest.read_bytes() + b"\n")
        self.check(review, "manifest_sha256")
        self.manifest.write_text(json.dumps({"archive_sha256": "0" * 64}))
        review["manifest_sha256"] = hashlib.sha256(self.manifest.read_bytes()).hexdigest()
        self.check(review, "archive_sha256")
        self.manifest.unlink()
        self.check(review, "candidate.tar.gz.json")

    def test_review_and_manifest_reject_ambiguous_json(self):
        self.write()
        review = self.pack()
        original = self.manifest.read_text()
        for field in ('"archive_sha256":"wrong"', '"extra":{"a":1,"a":2}',
                      '"extra":NaN', '"extra":Infinity', '"extra":-Infinity'):
            with self.subTest(field=field, document="review"):
                self.check("{" + field + "," + json.dumps(review)[1:], "Cannot read human review")
            with self.subTest(field=field, document="manifest"):
                self.manifest.write_text("{" + field + "," + original[1:])
                digest = hashlib.sha256(self.manifest.read_bytes()).hexdigest()
                self.check(review | {"manifest_sha256": digest}, "Cannot read manifest")
                self.manifest.write_text(original)

    def test_removed_notices_fail_even_with_updated_digest(self):
        self.write()
        grant = self.root / "LICENSE"
        grant.write_bytes(grant.read_bytes()[:-1])
        self.check(self.pack(), "LICENSE")
        grant.unlink()
        self.check(self.pack(), "LICENSE")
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
