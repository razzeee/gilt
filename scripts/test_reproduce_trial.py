import gzip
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

import reproduce_trial


def archive(data, timestamp=0):
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode="w") as tar:
        entry = tarfile.TarInfo("trial/gilt")
        entry.size = len(data)
        tar.addfile(entry, io.BytesIO(data))
    return gzip.compress(stream.getvalue(), mtime=timestamp)


class Difference(unittest.TestCase):
    def test_job_refuses_local_or_public_execution(self):
        for env in ({}, dict(GITHUB_ACTIONS="true", TRIAL_PRIVATE="false",
                            RUNNER_ENVIRONMENT="github-hosted")):
            result = subprocess.run([sys.executable, reproduce_trial.__file__, "job"],
                                    env=env, capture_output=True, text=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn("requires a private GitHub-hosted job", result.stderr)

    def test_private_jobs_share_only_read_only_inputs(self):
        template = reproduce_trial.ROOT / ".github/trial-builds.yml.in"
        workflow = template.read_text()
        self.assertEqual(workflow.count("runs-on: ubuntu-24.04"), 2)
        self.assertEqual(workflow.count("github.event.repository.private == true"), 2)
        self.assertNotRegex(workflow, r"upload|download|cache|needs:|secrets\.")
        for job, users in (("primary", [2001, 2002]), ("independent", [2003])):
            self.assertIn(f"  {job}:\n", workflow)
            image = "registry.example/gilt@sha256:" + "d" * 64
            commands = reproduce_trial.containers(job, image)
            self.assertEqual(len(commands), len(users))
            for uid, command in zip(users, commands):
                self.assertIn(f"--user={uid}:{uid}", command)
                self.assertIn("--network=none", command)
                self.assertIn("--pull=never", command)
                self.assertIn(image, command)
                mounts = [arg for arg in command if arg.startswith("--mount=")]
                self.assertEqual(len(mounts), 1)
                self.assertTrue(mounts[0].endswith(",dst=/input,readonly"))
        with self.assertRaises(ValueError):
            reproduce_trial.containers("primary", "registry.example/gilt:latest")

    @unittest.skipUnless(os.environ.get("GILT_TEST_REPRODUCE"), "requires a C build")
    def test_build_records_both_archives_and_manifest(self):
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "build"
            reproduce_trial.build(Path(os.environ["GILT_TEST_REPRODUCE"]), target)
            self.assertEqual(len(list(target.glob("*.tar.gz"))), 2)
            self.assertEqual(len(list(target.glob("*.tar.gz.json"))), 1)
            self.assertTrue((target / "build.json").is_file())
            self.assertEqual(target.stat().st_mode & 0o777, 0o700)

    def test_changed_member(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "trial.tar.gz"
            path.write_bytes(archive(b"abc"))
            other = path.with_name("other.tar.gz")
            other.write_bytes(archive(b"axc"))
            result = reproduce_trial.difference(path, other)
            self.assertEqual(result["entry"], "trial/gilt")
            self.assertEqual(result["tar_offset"], 513)
            index = result["offset"]
            self.assertEqual(path.read_bytes()[:index], other.read_bytes()[:index])
            self.assertNotEqual(path.read_bytes()[index], other.read_bytes()[index])

    def test_header_timestamp(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "trial.tar.gz"
            path.write_bytes(archive(b"abc"))
            other = path.with_name("other.tar.gz")
            other.write_bytes(archive(b"abc", 1))
            self.assertEqual(reproduce_trial.difference(path, other),
                             {"offset": 4, "field": "gzip.mtime"})


class Compare(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        root = Path(work.name)
        self.binary = root / "trial.tar.gz"
        self.source = root / "source.tar.gz"
        self.metadata = Path(f"{self.binary}.json")
        self.binary.write_bytes(archive(b"abc"))
        self.source.write_bytes(archive(b"source"))
        inputs = dict(revision="1" * 40, toolchain=dict(gcc="test"),
                      archive_sha256=hashlib.sha256(self.binary.read_bytes()).hexdigest(),
                      inputs={name: "a" * 64 for name in reproduce_trial.INPUTS})
        self.metadata.write_text(json.dumps(inputs))
        self.builds = []
        for i in range(3):
            folder = root / str(i)
            folder.mkdir()
            self.builds.append(folder)
            hashes = {}
            for path in (self.binary, self.metadata, self.source):
                (folder / path.name).write_bytes(path.read_bytes())
                hashes[path.name] = hashlib.sha256(path.read_bytes()).hexdigest()
            record = dict(inputs, sha256=hashes, host=("a" if i < 2 else "b") * 64,
                          uid=i, directory=f"work{i}", python="3", zlib="1")
            (folder / "build.json").write_text(json.dumps(record))

    def compare(self, *builds, status=1):
        result = subprocess.run([sys.executable, reproduce_trial.__file__, "compare",
                                 self.binary, self.source, *builds], capture_output=True, text=True)
        self.assertEqual(result.returncode, status, result)
        return json.loads(result.stdout)

    def test_two_matching_local_builds_leave_independent_check_pending(self):
        report = self.compare(*self.builds[:2])
        self.assertEqual(report["clean_rebuild"], "passed")
        self.assertEqual(report["independent_rebuild"], "pending")
        self.assertEqual(len(report["builds"]), 2)

    def test_a_distinct_host_hash_cannot_replace_job_evidence(self):
        first, second, third = self.builds
        self.assertIn("reused host", self.compare(first, second, first)["error"])
        self.assertIn("same host", self.compare(first, third)["error"])
        self.assertIn("different users", self.compare(first, first)["error"])
        report = self.compare(*self.builds)
        self.assertIn("job evidence", report["error"])
        self.assertEqual(report["independent_rebuild"], "failed")

    def test_build_inputs_and_receipts_must_agree(self):
        receipt = self.builds[-1] / "build.json"
        original = json.loads(receipt.read_bytes())
        for field, value in (("revision", "2" * 40), ("toolchain", {}), ("python", "other"),
                             ("zlib", "other"), ("sha256", {}), ("host", ""), ("uid", None)):
            with self.subTest(field=field):
                receipt.write_text(json.dumps(original | {field: value}))
                report = self.compare(*self.builds)
                self.assertEqual(report["independent_rebuild"], "failed")
                self.assertIn(field, report["error"])

    def job_records(self):
        expected = self.binary.parent / "expected.json"
        inputs = dict(revision="1" * 40, image="registry.example/gilt@sha256:" + "d" * 64,
                      repository="example/gilt", run="321", attempt="2")
        expected.write_text(json.dumps(inputs))
        for i, folder in enumerate(self.builds):
            receipt = folder / "build.json"
            job = dict(inputs, name="primary" if i < 2 else "independent",
                       runner="github-hosted", container=str(i + 1) * 64,
                       clean=True, network="none", writable_mounts=[])
            receipt.write_text(json.dumps(json.loads(receipt.read_bytes()) |
                                          dict(uid=2001 + i, job=job)))
        return expected

    def test_matching_private_records_do_not_authenticate_hosted_jobs(self):
        expected = self.job_records()
        report = self.compare(*self.builds, "--expect", expected, status=0)
        self.assertEqual(report["private_comparison"], "passed")
        self.assertEqual(report["independent_rebuild"], "pending")
        self.assertIn("job evidence", self.compare(*self.builds)["error"])
        receipt = self.builds[0] / "build.json"
        row = json.loads(receipt.read_bytes())
        del row["job"]
        receipt.write_text(json.dumps(row))
        self.assertIn("missing job evidence", self.compare(*self.builds, "--expect", expected)["error"])

    def test_matching_receipts_cannot_choose_their_own_image_or_revision(self):
        expected = self.job_records()
        inputs = json.loads(expected.read_bytes())
        for change in (dict(revision="2" * 40), dict(image="example/gilt:latest"),
                       dict(image="registry.example/gilt@sha256:" + "b" * 64)):
            expected.write_text(json.dumps(inputs | change))
            self.assertIn("error", self.compare(*self.builds, "--expect", expected))

    def test_isolation_and_run_inputs_are_required_for_every_job(self):
        expected = self.job_records()
        for folder in self.builds:
            path = folder / "build.json"
            original = json.loads(path.read_bytes())
            for key, value in (("image", "registry.example/gilt:latest"),
                               ("image", "registry.example/gilt@sha256:" + "e" * 64),
                               ("runner", "self-hosted"), ("run", "322"), ("attempt", "1"),
                               ("name", "other"), ("repository", "another/gilt"),
                               ("clean", 1), ("network", "bridge"), ("writable_mounts", ["cache"]),
                               ("container", "2" * 64 if folder == self.builds[0] else "1" * 64)):
                with self.subTest(folder=folder.name, key=key):
                    path.write_text(json.dumps(original | {"job": original["job"] | {key: value}}))
                    report = self.compare(*self.builds, "--expect", expected)
                    self.assertEqual(report["independent_rebuild"], "failed")
            path.write_text(json.dumps(original))

    def test_identical_bytes_on_shared_storage_do_not_count_as_separate_outputs(self):
        expected = self.job_records()
        path = self.builds[2] / self.source.name
        path.unlink()
        path.hardlink_to(self.builds[0] / self.source.name)
        self.assertIn("shared", self.compare(*self.builds, "--expect", expected)["error"])

    def test_a_second_copy_of_the_binary_cannot_replace_the_source(self):
        expected = self.job_records()
        self.source = self.binary
        for folder in self.builds:
            path = folder / "build.json"
            record = json.loads(path.read_bytes())
            del record["sha256"]["source.tar.gz"]
            path.write_text(json.dumps(record))
        self.assertIn("distinct", self.compare(*self.builds, "--expect", expected)["error"])

    def test_relabeling_a_local_build_does_not_make_it_independent(self):
        first, second, third = self.builds
        replay = json.loads((first / "build.json").read_bytes())
        (third / "build.json").write_text(json.dumps(replay | {"host": "c" * 64}))
        self.assertIn("directory", self.compare(first, second, third)["error"])

    def test_conflicting_host_claims_are_invalid(self):
        path = self.builds[-1] / "build.json"
        path.write_text('{"host": "' + "a" * 64 + '",' + path.read_text()[1:])
        self.assertIn("Duplicate", self.compare(*self.builds)["error"])

    def test_report_names_first_changed_asset_even_when_receipt_is_stale(self):
        folder = self.builds[-1]
        for path, data, field in ((self.source, archive(b"source", 1), "gzip.mtime"),
                                  (self.metadata, self.metadata.read_bytes() + b"\n", "manifest"),
                                  (self.binary, archive(b"axc"), "tar.data")):
            (folder / path.name).write_bytes(data)
            report = self.compare(*self.builds)
            self.assertEqual(report["mismatch"]["file"], path.name)
            self.assertEqual(report["mismatch"]["field"], field)
            self.assertEqual(report["independent_rebuild"], "failed")
