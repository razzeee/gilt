import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from scripts.retirement_platforms import validate_linux


REVISION = "a" * 40
X86 = "linux-x86_64"
ARM = "linux-arm64"
CHECKS = {
    X86: ("exe-c", "exe-llvm", "exe-direct", "runtime", "runtime-verified",
          "runtime-direct", "runtime-direct-verified", "object", "staticlib",
          "sharedlib", "sharedlib-llvm", "sharedlib-c", "runtime-sharedlib"),
    ARM: ("exe-direct", "object", "sharedlib"),
}


class LinuxEvidence(unittest.TestCase):
    def setUp(self):
        self.artifacts = {
            target: {name: f"{index:064x}" for index, name in enumerate(names, 1)}
            for target, names in CHECKS.items()
        }
        self.records = [
            dict(schema="gilt-platform-v1", target=target, revision=REVISION,
                 builder=target, host=target, execution="native", rust_free=True,
                 checks={name: dict(sha256=digest, status="passed")
                         for name, digest in hashes.items()})
            for target, hashes in self.artifacts.items()
        ]

    def test_trial_host_cannot_cover_arm(self):
        self.assertEqual(validate_linux(self.records, REVISION, self.artifacts), [])
        errors = validate_linux(self.records[:1], REVISION, self.artifacts)
        self.assertIn(ARM, " ".join(errors))

    def test_linux_command_rejects_duplicate_fields_and_stale_records(self):
        with tempfile.TemporaryDirectory() as work:
            records = Path(work) / "records.json"
            pins = Path(work) / "pins.json"
            pins.write_text(json.dumps(self.artifacts))
            command = [sys.executable, "scripts/retirement_platforms.py", REVISION, pins, records]
            raw = json.dumps(self.records)
            for content, status, reason in (
                (raw, 0, ""),
                (raw.replace(REVISION, "b" * 40), 1, "revision"),
                (raw.replace('"host":', '"host": "other", "host":'), 1, "Duplicate"),
            ):
                records.write_text(content)
                run = subprocess.run(command, capture_output=True, text=True)
                self.assertEqual(run.returncode, status, run.stderr)
                self.assertIn(reason, run.stderr)

    def test_only_native_rust_free_runs_count(self):
        for field, value in (("builder", X86), ("host", X86), ("execution", "cross-build"),
                             ("execution", "emulated"), ("execution", "translated"),
                             ("rust_free", False), ("rust_free", 1), ("schema", "trial")):
            with self.subTest(field=field, value=value):
                records = [self.records[0], self.records[1] | {field: value}]
                errors = validate_linux(records, REVISION, self.artifacts)
                self.assertIn(ARM, " ".join(errors))
                self.assertIn(field, " ".join(errors))

    def test_require_the_selected_revision_and_every_consumer_digest(self):
        self.assertTrue(validate_linux(self.records, "b" * 40, self.artifacts))
        for record in self.records:
            target = record["target"]
            checks = record["checks"]
            for name in CHECKS[target]:
                with self.subTest(target=target, name=name):
                    result = checks.pop(name)
                    for replacement in (None, result | {"status": "skipped"},
                                        result | {"sha256": "f" * 64}):
                        if replacement:
                            checks[name] = replacement
                        errors = validate_linux(self.records, REVISION, self.artifacts)
                        self.assertIn(name, " ".join(errors))
                    checks[name] = result
                    digest = self.artifacts[target].pop(name)
                    self.assertTrue(validate_linux(self.records, REVISION, self.artifacts))
                    self.artifacts[target][name] = digest

    def test_refuse_ambiguous_or_malformed_inputs(self):
        x86, arm = self.records
        for records in (None, [], [x86, arm, arm], [x86, arm, {}], [x86, None],
                        [x86, arm | {"target": []}], [x86, arm | {"target": "other"}],
                        [x86, arm | {"checks": None}], [x86, arm | {"emulated": True}],
                        [x86, arm | {"checks": arm["checks"] | {"unknown": {}}}]):
            self.assertTrue(validate_linux(records, REVISION, self.artifacts))
        for pins in (None, {}, {X86: {}, ARM: None}, self.artifacts | {"other": {}}):
            self.assertTrue(validate_linux(self.records, REVISION, pins))
        for record in self.records:
            record["revision"] = "HEAD"
        self.assertTrue(validate_linux(self.records, "HEAD", self.artifacts))
