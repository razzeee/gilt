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

import trial_review
from linux_manifest import digest
from package_trial import ROOT, encode
from release_policy import Candidate, Policy, Result, Workflow
from trial_review import INVENTORY, authenticate, require_transfer


class PublicTrial(unittest.TestCase):
    private = (b"/home/fiction/work", b"fixture-node-43", b"operator-rose",
               b"192.0.2.21", b"Bearer fictional-token")

    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.workflow = Workflow("fixture", "fixture/gilt", ".github/workflows/trial.yml")
        version = "2026.12.0-alpha.1"
        host = "x86_64-unknown-linux-gnu"
        self.trial = Path(work.name) / f"gilt-{version}-{host}.tar.gz"
        self.source = Path(work.name) / f"gilt-{version}-source.tar.gz"
        self.manifest = Path(f"{self.trial}.json")
        for path in (self.trial, self.source):
            self.pack(path, b"fixture")
        self.manifest.write_bytes(encode(dict(version=version, host=host)))
        self.reviewed = Candidate(version, "a" * 40, host, digest(self.trial),
                                  digest(self.source), digest(self.manifest), digest(INVENTORY))

    def pack(self, path, data):
        with tarfile.open(path, "w:gz") as archive:
            member = tarfile.TarInfo("fixture")
            member.size = len(data)
            archive.addfile(member, io.BytesIO(data))

    def test_only_reviewed_provenance_goes_into_public_output(self):
        public = trial_review.public_output(self.reviewed, self.workflow)
        self.assertEqual(set(public), {"receipt.json", "release-notes.md", "workflow"})
        self.assertEqual(json.loads(public["receipt.json"]), {
            "candidate": vars(self.reviewed), "workflow": vars(self.workflow)})
        self.assertIn(b"2026.12.0-alpha.1", public["release-notes.md"])
        self.assertIn(self.reviewed.revision.encode(), public["workflow"])
        self.assertNotIn(str(self.trial.parent).encode(), b"".join(public.values()))

    def test_keep_private_data_out_of_every_transfer_channel(self):
        public = trial_review.public_output(self.reviewed, self.workflow)

        def check(output):
            return trial_review.require_privacy(self.reviewed, self.workflow, self.trial,
                                                self.source, output, private_values=self.private)

        self.assertEqual(check(public), Result("privacy", self.reviewed, self.workflow, "passed"))
        for value in self.private:
            for path in (self.trial, self.source, self.manifest):
                original = path.read_bytes()
                if path == self.manifest:
                    path.write_bytes(encode(json.loads(original) | {"extra": value.decode()}))
                else:
                    self.pack(path, value)
                with self.subTest(channel=path.name):
                    with self.assertRaisesRegex(ValueError, "privacy") as error:
                        check(public)
                    self.assertNotIn(value.decode(), str(error.exception))
                path.write_bytes(original)
            for name in (*public, "raw.log", "config.json"):
                with self.subTest(channel=name):
                    with self.assertRaisesRegex(ValueError, "privacy") as error:
                        check(public | {name: public.get(name, b"") + value})
                    self.assertNotIn(value.decode(), str(error.exception))

    def test_matching_hashes_do_not_excuse_embedded_private_values(self):
        for value in self.private:
            for path, field in ((self.trial, "archive_sha256"), (self.source, "source_sha256"),
                                (self.manifest, "manifest_sha256")):
                original = path.read_bytes()
                if path == self.manifest:
                    path.write_bytes(encode({"toolchain": {"gcc": value.decode()}}))
                else:
                    self.pack(path, value)
                candidate = replace(self.reviewed, **{field: digest(path)})
                output = trial_review.public_output(candidate, self.workflow)
                with self.subTest(field=field):
                    with self.assertRaisesRegex(ValueError, "privacy") as error:
                        trial_review.require_privacy(candidate, self.workflow, self.trial,
                                                     self.source, output, private_values=(value,))
                    self.assertNotIn(value.decode(), str(error.exception))
                path.write_bytes(original)

    def test_transfer_stops_before_authentication_or_printing_private_data(self):
        policy = Policy(frozenset(), frozenset(), self.workflow)
        output = trial_review.public_output(self.reviewed, self.workflow)
        for values in ((), (b"",), (b"fixture/gilt",)):
            with self.assertRaisesRegex(ValueError, "privacy") as error:
                require_transfer(policy, self.trial, self.source, None, "operator-rose", None, None,
                                 reviewed=self.reviewed, output=output, private_values=values)
            self.assertNotIn("operator-rose", str(error.exception))
            self.assertNotIn("fixture/gilt", str(error.exception))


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

    def test_temporary_upload_requires_an_exact_human_principal(self):
        scope = INVENTORY.read_bytes()
        self.sign(scope)
        self.signers.write_text("* " + self.key.with_suffix(".pub").read_text())
        with self.assertRaisesRegex(ValueError, "approval"):
            authenticate(scope, "fixture", self.signers, self.signature)
        with self.assertRaisesRegex(ValueError, "approval"):
            authenticate(scope, "fixture", None, None)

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
                      for name in ("inventory", "matching_source", "privacy")}
            policy.require_distribution(candidate, review, checks)
            if candidate == original:
                with self.assertRaisesRegex(ValueError, "inventory"):
                    policy.require_distribution(edited, review, checks)
        self.sign(encode(json.loads(scope)))
        for field, value in (("component", "new"), ("host_tools", {}), ("terms", "new"),
                             ("host_runtime", {}), ("grant", "new"), ("license", "new"),
                             ("obligations", "new"), ("source_only", []), ("flattened", []),
                             ("notices", {}), ("bundled_dependencies", ["new"])):
            changed = encode(json.loads(scope) | {field: value})
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "approval"):
                authenticate(changed, "fixture", self.signers, self.signature)

    @unittest.skipUnless(os.environ.get("GILT_TRIAL_SOURCE"), "requires private archive pair")
    def test_verification_upload_requires_both_archives_and_matching_rebuild(self):
        trial = Path(os.environ["GILT_TRIAL_ARCHIVE"])
        source = Path(os.environ["GILT_TRIAL_SOURCE"])
        policy = Policy(frozenset({"fixture"}), frozenset(),
                        Workflow("fixture", "fixture/gilt", ".github/workflows/trial.yml"))
        candidate = Candidate("2026.12.0-alpha.1", os.environ["GILT_TRIAL_REVISION"],
                              "x86_64-unknown-linux-gnu", digest(trial), digest(source),
                              digest(Path(f"{trial}.json")), digest(INVENTORY))
        result = Result("matching_source", candidate, policy.workflow, "passed")

        def transfer(archive, evidence):
            return require_transfer(policy, trial, archive, evidence, "fixture",
                                    self.signers, self.signature, reviewed=candidate,
                                    output=trial_review.public_output(candidate, policy.workflow),
                                    private_values=PublicTrial.private)

        with self.assertRaisesRegex(ValueError, "privacy"):
            transfer(self.work / "missing", result)
        extra = self.work / source.name
        with tarfile.open(extra, "w:gz") as archive:
            archive.addfile(tarfile.TarInfo("gilt-2026.12.0-alpha.1-source/unlisted"))
        with self.assertRaisesRegex(SystemExit, "unlisted"):
            trial_review.check_inventory(trial, extra)

        changed = self.work / trial.name
        manifest = json.loads(Path(f"{trial}.json").read_bytes())
        self.assertEqual(manifest["revision"], candidate.revision)
        measured = manifest["runtime"]["glibc_required"]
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
        pair = self.work / "changed" / source.name
        pair.parent.mkdir()
        with self.assertRaisesRegex(ValueError, "runtime differs from packaged executables"):
            trial_review.check_inventory(changed, source)
        manifest["runtime"]["libraries"].append("libx.so.6")
        Path(f"{changed}.json").write_bytes(encode(manifest))
        subprocess.run([sys.executable, ROOT / "scripts/trial_source.py", changed, pair],
                       check=True, stdout=subprocess.PIPE)
        with self.assertRaisesRegex(ValueError, "baseline: unreviewed linked dependency"):
            trial_review.check_inventory(changed, pair)

        if measured == "2.38" and json.loads(INVENTORY.read_bytes())["host_runtime"]["glibc_required"] == "2.44":
            with self.assertRaisesRegex(ValueError, "measured glibc 2.38.*inventory requires 2.44"):
                transfer(source, result)
            return
        self.assertEqual(trial_review.check_inventory(trial, source), candidate)
        with self.assertRaisesRegex(ValueError, "approval"):
            transfer(source, result)
        self.sign(INVENTORY.read_bytes())
        self.assertEqual(transfer(source, result).candidate, candidate)
        with self.assertRaisesRegex(ValueError, "matching_source"):
            transfer(source, None)
