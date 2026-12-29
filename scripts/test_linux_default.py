import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import compare_installed
import linux_default


class LinuxDefault(unittest.TestCase):
    def test_exact_workflow_needs_both_compilers_and_a_real_exit_code(self):
        entry = "check FILE (repaired identity)"
        rows = {tool: [{"argv": [tool, "check", "repaired.gilt"], "exit": 0, "stderr": "",
                        "stdout": "identity: verified (256 admitted inputs / 256 total)\n"
                                  "passed; 0 tests passed\n"}] for tool in ("installed", "production")}
        workflows = {entry: rows}
        digest = "a" * 64
        report = dict(production_revision=compare_installed.REVISION,
                      production_sha256=digest, input=compare_installed.SOURCE,
                      cases={}, workflows=workflows, **compare_installed.audit({}, workflows, digest))
        self.assertNotIn(entry, linux_default.comparison_gaps(report, digest)["production"])
        installed = rows["installed"][0]
        for change in ({"exit": False}, {"skipped": True}, {"stdout": ""}, {"argv": ["gilt", "check"]},
                       {"argv": rows["production"][0]["argv"]}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                rows["installed"] = [installed | change]
                linux_default.comparison_gaps(report, digest)
        del rows["installed"]
        with self.assertRaises(ValueError):
            linux_default.comparison_gaps(report, digest)

    def test_replay_rejects_a_passing_summary_after_output_changes(self):
        command = "check boundary.gilt --edition 1 --json"
        code, expected = compare_installed.CHECKS[command]
        cases = {command: {"status": "passing", **{
            tool: {"argv": [tool, *command.split()], "exit": code, "stderr": "",
                   "stdout": json.dumps(expected), "matches": True}
            for tool in ("installed", "production")}}}
        digest = "a" * 64
        report = dict(production_revision=compare_installed.REVISION,
                      production_sha256=digest, input=compare_installed.SOURCE,
                      cases=cases, workflows={}, **compare_installed.audit(cases, {}, digest))
        gaps = linux_default.comparison_gaps(report, digest)
        self.assertNotIn("check FILE --edition 1 --json", gaps["production"])
        self.assertEqual(gaps["production"]["skills"], "untested")
        for field in ("checks", "follow_up", "reviewed_tests", "inventory", "blocking"):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, field):
                linux_default.comparison_gaps(dict(report, **{field: {}}), digest)
        cases[command]["installed"]["stdout"] = "{}"
        with self.assertRaisesRegex(ValueError, "check boundary.gilt"):
            linux_default.comparison_gaps(report, digest)

    def test_each_job_needs_a_distinct_passing_artifact_for_this_release(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            jobs = {}
            for name in ("bootstrap", "check", "clean_trial", "c", "direct"):
                artifact = name.encode()
                (root / (name + (".json" if name in ("c", "direct") else ".log"))).write_bytes(artifact)
                jobs[name] = {"status": "passed", "sha256": hashlib.sha256(artifact).hexdigest()}
            revision = "a" * 40
            record = dict(host="x86_64-unknown-linux-gnu", revision=revision,
                          archive_sha256="b" * 64, results=jobs)

            def blockers():
                return linux_default.artifact_blockers(root, record, revision, "b" * 64)

            self.assertEqual(blockers(), {})
            for name, result in jobs.items():
                for status in ("failed", "skipped", None):
                    with self.subTest(name=name, status=status):
                        result["status"] = status
                        self.assertIn(name, blockers())
                result["status"] = "passed"
            record["revision"] = "c" * 40
            self.assertIn("revision", blockers())
            record["revision"] = revision
            record["archive_sha256"] = "d" * 64
            self.assertIn("archive_sha256", blockers())
            record["archive_sha256"] = "b" * 64
            (root / "c.json").unlink()
            (root / "direct.json").write_text("stale")
            jobs["check"] = jobs["bootstrap"]
            (root / "check.log").write_text("bootstrap")
            del jobs["clean_trial"]
            self.assertTrue({"c", "direct", "check", "clean_trial"} <= blockers().keys())

    def test_missing_evidence_keeps_the_current_default(self):
        with tempfile.TemporaryDirectory() as work:
            result = subprocess.run(
                [sys.executable, Path(__file__).with_name("linux_default.py"), work,
                 "--sha256", "a" * 64], text=True, capture_output=True)
        self.assertEqual(result.returncode, 1, result.stderr)
        decision = json.loads(result.stdout)
        self.assertEqual(decision["decision"], "NO SWITCH")
        self.assertEqual(decision["inventory_revision"], compare_installed.REVISION)
        for item in ("c", "direct", "bootstrap", "check", "clean_trial", "rollback",
                     "performance", "dependencies", "inventory_review"):
            self.assertIn(item, decision["blockers"])
