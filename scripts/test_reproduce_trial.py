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
        inputs = dict(revision="1" * 40, toolchain=dict(gcc="test"))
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

    def test_only_a_distinct_host_can_complete_the_comparison(self):
        first, second, third = self.builds
        self.assertIn("reused host", self.compare(first, second, first)["error"])
        self.assertIn("same host", self.compare(first, third)["error"])
        self.assertIn("different users", self.compare(first, first)["error"])
        report = self.compare(*self.builds, status=0)
        self.assertEqual(report["independent_rebuild"], "passed")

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
