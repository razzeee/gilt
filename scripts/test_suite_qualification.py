import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import trial_stages
from linux_manifest import digest
from test_trial_comparison import copy_trial_checkout


class Qualification(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.tree = self.root / "checkout"
        copy_trial_checkout(self.tree)
        self.env = dict(PATH=os.environ["PATH"], HOME=str(self.root))
        self.git("init", "-q")
        self.git("add", ".")
        self.git("commit", "-qm", "Fixture")
        self.archive = self.root / "private.tar.gz"
        self.receipt = self.root / "stages.json"

    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "user.name=Test", "-c", "user.email=t@example.org", *args],
            cwd=self.tree, env=self.env, text=True).strip()

    def dev(self, *args):
        return subprocess.run(["scripts/dev", "suite", *args], cwd=self.tree, env=self.env,
                              text=True, capture_output=True, timeout=15)

    def test_explicit_inputs_only_for_qualification(self):
        result = self.dev("qualification")
        self.assertEqual(result.returncode, 2)
        for flag in ("--archive", "--revision", "--receipt", "--receipt-sha256"):
            self.assertIn(flag, result.stderr)
        self.assertEqual(self.dev("full", "--archive", "private").returncode, 2)

    def candidate(self):
        revision = self.git("rev-parse", "HEAD")
        self.archive.write_bytes(b"fixture")
        Path(f"{self.archive}.json.sig").write_bytes(b"fixture")
        (self.root / "allowed-signers").touch()
        Path(f"{self.archive}.json").write_text(json.dumps(dict(
            host=trial_stages.HOST, revision=revision, archive_sha256=digest(self.archive))))
        record = trial_stages.inputs(self.root, self.archive, revision)
        record["construction"]["verify"][1] = str(self.tree / "scripts/verify_linux.py")
        record["stages"] = {}
        for route in ("c", "direct"):
            stage = self.root / route
            stage.mkdir()
            for name in ("gilt-driver driver compiler scan pure elf lower scalar.h scalar.mjs "
                         "scalar.smt2 baseline native_io.c runtime.c project samples response "
                         "report projects").split():
                (stage / name).write_text(route)
            (stage / "gilt-driver").chmod(0o700)
            record["stages"][route] = trial_stages.route(route, stage)
        self.receipt.write_text(json.dumps(record))
        self.revision = revision
        return record

    def qualification(self, *args):
        return self.dev("qualification", "--archive", self.archive, "--receipt", self.receipt,
                        "--revision", self.revision, "--receipt-sha256", digest(self.receipt), *args)

    def qualify(self, status):
        result = self.qualification()
        self.assertEqual(result.returncode, status, result)
        self.assertIn("candidate not executed", result.stdout)
        path, = (self.tree / "target/verification").glob("*/summary.json")
        for text in (result.stdout, result.stderr, path.read_text(), path.with_name("tests.log").read_text()):
            self.assertNotIn(str(self.root), text.replace(str(path.parent), ""))
        report = json.loads(path.read_text())
        for skip in report["skips"]:
            self.assertIn(skip["reason"], result.stdout)
        return report

    def test_local_checks_leave_external_evidence_outstanding(self):
        record = self.candidate()
        report = self.qualify(0)
        self.assertEqual(report["scope"], "candidate identity and synthetic host fixtures")
        self.assertIs(report["candidate_executed"], False)
        self.assertEqual(report["missing_evidence"], ["independent host", "redistribution review", "release"])
        self.assertEqual(report["candidate"]["receipt_sha256"], digest(self.receipt))
        self.assertEqual(report["candidate"]["archive_sha256"], digest(self.archive))
        for route in ("c", "direct"):
            self.assertEqual(report["candidate"]["stages"][route],
                             record["stages"][route]["installation_sha256"])
        self.assertEqual(report["selection"], [
            "test_trial_host.TrialHost.test_no_execution_cannot_qualify",
            "test_trial_host.TrialHost.test_source_for_another_manifest_is_rejected",
            "test_trial_host.TrialHost.test_stale_inputs_stop_before_execution",
        ])

    def blocked(self, reason):
        report = self.qualify(1)
        self.assertIn(reason, report["preflight_error"])
        self.assertEqual(report["tests"], "not run")
        self.assertEqual(report["coverage"], "failed")
        self.assertEqual(report["selection"], [])
        self.assertEqual(report["counts"]["run"], 0)

    def test_reuse_requires_exact_revision_and_builds(self):
        (self.tree / ".gitignore").write_text("target/\n__pycache__/\n")
        self.git("add", ".gitignore")
        self.git("commit", "-qm", "Ignore build outputs")
        self.candidate()
        tool = self.root / "dirname"
        shutil.copy(shutil.which("dirname"), tool)
        self.env["PATH"] = str(self.root) + ":" + self.env["PATH"]
        self.qualify(0)
        path, = (self.tree / "target/verification").glob("*/summary.json")

        def compare():
            return self.qualification("--reuse", path)

        result = compare()
        self.assertEqual(result.returncode, 0, result)
        self.assertIn("independent host", result.stdout)
        self.env["GILT_REFERENCE"] = "missing"
        self.assertEqual(compare().returncode, 0)
        with tool.open("ab") as stream:
            stream.write(b"\n")
        (self.root / "direct/driver").write_text("changed")
        result = compare()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("candidate", result.stderr)
        self.assertIn("tools.dirname", result.stderr)
        (self.root / "direct/driver").write_text("direct")
        self.git("commit", "--allow-empty", "-qm", "Same tree")
        result = compare()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("revision", result.stderr)

    def test_missing_direct_build(self):
        self.candidate()
        shutil.rmtree(self.root / "direct")
        self.blocked("direct")

    def test_retirement_rechecks_local_artifacts_without_granting_hosted_credit(self):
        record = self.candidate()
        pin = digest(self.receipt)

        def report():
            run = self.dev("retirement", "--archive", self.archive, "--receipt", self.receipt,
                           "--revision", self.revision, "--receipt-sha256", pin)
            self.assertEqual(run.returncode, 1, run)
            self.assertNotIn(str(self.root), run.stdout)
            data = json.loads(run.stdout)
            self.assertFalse(data["ready"])
            results = data["requirements"]
            self.assertEqual(results["inventory"]["status"], "failed")
            for name in ("hosted-reproduction", "minimum-host", "public-release"):
                self.assertEqual(results[name]["status"], "missing")
            return data

        initial = report()
        self.assertEqual(initial["requirements"]["candidate"]["status"], "passed")
        self.assertEqual(initial["artifacts_sha256"]["archive"], record["archive_sha256"])
        (self.root / "direct/compiler").write_text("changed")
        changed = report()["requirements"]["candidate"]
        self.assertEqual(changed["status"], "stale")
        self.assertIn("direct", changed["reason"])
        self.assertIn("stale", changed["reason"])
        self.revision = "a" * 40
        stale = report()
        self.assertEqual(stale["revision"], self.revision)
        self.assertEqual(stale["requirements"]["revision"]["status"], "stale")
        self.assertEqual(stale["requirements"]["candidate"]["status"], "stale")
        self.archive.unlink()
        (self.root / "c/compiler").write_text("changed")
        results = report()["requirements"]
        self.assertEqual(results["archive"]["status"], "missing")
        for route in ("c", "direct"):
            self.assertEqual(results[f"stage/{route}"]["status"], "stale")

    def test_changed_archive(self):
        self.candidate()
        self.archive.write_bytes(b"changed")
        self.blocked("archive_sha256")

    def test_receipt_for_other_revision(self):
        record = self.candidate()
        self.receipt.write_text(json.dumps(dict(record, revision="a" * 40)))
        self.blocked("revision")

    def test_incomplete_receipt(self):
        self.candidate()
        self.receipt.write_text("{}")
        self.blocked("receipt")

    def test_required_fixture_skip_fails_coverage(self):
        module = self.tree / "scripts/test_trial_host.py"
        module.write_text(module.read_text().replace(
            "    def test_no_execution_cannot_qualify",
            '    @unittest.skip("fixture unavailable")\n    def test_no_execution_cannot_qualify'))
        self.git("commit", "-qam", "Skip a required check")
        self.candidate()
        report = self.qualify(1)
        self.assertEqual(report["coverage"], "failed")
        self.assertEqual(report["unexpected_skips"],
                         ["test_trial_host.TrialHost.test_no_execution_cannot_qualify"])
        self.assertEqual(report["skips"][0]["reason"], "fixture unavailable")
