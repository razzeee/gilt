from dataclasses import replace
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

from linux_manifest import digest
from package_trial import ROOT, encode
from release_policy import Candidate, Policy, Result, Workflow
from trial_review import INVENTORY, authenticate, require_transfer


class Redistribution(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        self.key = self.work / "fixture"
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", self.key], check=True)
        self.signers = self.work / "allowed"
        self.signers.write_text("fixture " + self.key.with_suffix(".pub").read_text())
        self.signature = self.work / "approval"

    def sign(self, data):
        self.signature.write_bytes(subprocess.check_output(
            ["ssh-keygen", "-q", "-Y", "sign", "-n", "gilt-redistribution-approved-v1",
             "-f", self.key], input=data))

    def test_only_designated_signer_can_approve_exact_scope(self):
        scope = INVENTORY.read_bytes()
        self.sign(scope)
        review = authenticate(scope, "fixture", self.signers, self.signature)
        self.assertEqual(review.inventory_sha256, hashlib.sha256(scope).hexdigest())
        for data, identity in ((scope, "other"), (scope + b" new terms", "fixture")):
            with self.assertRaisesRegex(ValueError, "approval"):
                authenticate(data, identity, self.signers, self.signature)

    def test_signed_unresolved_grants_still_fail(self):
        scope = json.loads(INVENTORY.read_bytes())
        for field, value in (("grant", "unknown"), ("unresolved", ["runtime"]),
                             ("notices", {}), ("obligations", "")):
            data = json.dumps(scope | {field: value}).encode()
            self.sign(data)
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "grant"):
                authenticate(data, "fixture", self.signers, self.signature)

    def test_ordinary_edit_reuses_approval_but_requires_fresh_checks(self):
        scope = INVENTORY.read_bytes()
        self.sign(scope)
        policy = Policy(frozenset({"fixture"}), frozenset(), Workflow("test", "repo", "workflow"))
        review = authenticate(scope, "fixture", self.signers, self.signature)
        original = Candidate("2026.12.0-alpha.1", "a" * 40, "x86_64-unknown-linux-gnu",
                             "1" * 64, "2" * 64, "3" * 64, review.inventory_sha256)
        edited = replace(original, revision="b" * 40, archive_sha256="4" * 64,
                         source_sha256="5" * 64, manifest_sha256="6" * 64)
        for candidate in (original, edited):
            checks = {name: Result(name, candidate, policy.workflow, "passed")
                      for name in ("inventory", "matching_source")}
            policy.require_distribution(candidate, review, checks)
            if candidate == original:
                with self.assertRaisesRegex(ValueError, "inventory"):
                    policy.require_distribution(edited, review, checks)
        self.sign(encode(json.loads(scope)))
        for field, value in (("component", "new"), ("host_tools", {}), ("terms", "new"),
                             ("notices", {}), ("bundled_dependencies", ["new"])):
            changed = encode(json.loads(scope) | {field: value})
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "approval"):
                authenticate(changed, "fixture", self.signers, self.signature)

    @unittest.skipUnless(os.environ.get("GILT_TRIAL_SOURCE"), "requires private archive pair")
    def test_verification_upload_requires_both_archives_and_matching_rebuild(self):
        trial = Path(os.environ["GILT_TRIAL_ARCHIVE"])
        source = Path(os.environ["GILT_TRIAL_SOURCE"])
        policy = Policy(frozenset({"fixture"}), frozenset(), Workflow("test", "repo", "workflow"))
        candidate = Candidate("2026.12.0-alpha.1", os.environ["GILT_TRIAL_REVISION"],
                              "x86_64-unknown-linux-gnu", digest(trial), digest(source),
                              digest(Path(f"{trial}.json")), digest(INVENTORY))
        result = Result("matching_source", candidate, policy.workflow, "passed")
        self.sign(INVENTORY.read_bytes())

        def transfer(archive, evidence):
            return require_transfer(policy, trial, archive, evidence, "fixture",
                                    self.signers, self.signature)

        self.assertEqual(transfer(source, result).candidate, candidate)
        with self.assertRaisesRegex(ValueError, "matching_source"):
            transfer(source, None)
        with self.assertRaises(FileNotFoundError):
            transfer(self.work / "missing", result)
        extra = self.work / "extra.tar.gz"
        with tarfile.open(extra, "w:gz") as archive:
            archive.addfile(tarfile.TarInfo("gilt-2026.12.0-alpha.1-source/unlisted"))
        with self.assertRaisesRegex(SystemExit, "unlisted"):
            transfer(extra, result)

        changed = self.work / trial.name
        manifest = json.loads(Path(f"{trial}.json").read_bytes())
        with tarfile.open(trial) as original, tarfile.open(changed, "w:gz") as rebuilt:
            for member in original:
                data = original.extractfile(member) if member.isfile() else None
                if member.name.endswith("/baseline"):
                    payload = data.read().replace(b"libc.so.6", b"libx.so.6")
                    manifest["entries"]["baseline"]["sha256"] = hashlib.sha256(payload).hexdigest()
                    data = io.BytesIO(payload)
                rebuilt.addfile(member, data)
        manifest["archive_sha256"] = digest(changed)
        Path(f"{changed}.json").write_bytes(encode(manifest))
        pair = self.work / "changed-source.tar.gz"
        subprocess.run([sys.executable, ROOT / "scripts/trial_source.py", changed, pair],
                       check=True, stdout=subprocess.PIPE)
        with self.assertRaisesRegex(ValueError, "baseline: unreviewed linked dependency"):
            require_transfer(policy, changed, pair, result, "fixture", self.signers, self.signature)
