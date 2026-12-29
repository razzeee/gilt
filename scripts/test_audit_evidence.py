import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


class EvidenceAudit(unittest.TestCase):
    def test_historical_audit_checks_each_recorded_path_and_digest(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            script = Path(__file__).resolve().with_name("audit_evidence.py")
            original_archive = script.parents[1] / "evidence"
            archive = root / "evidence"
            for name in ("transfer", "recovery", "chunks"):
                shutil.copytree(original_archive / name, archive / name)
            shutil.copyfile(original_archive / "workflow-benchmark.json", archive / "workflow-benchmark.json")

            def audit():
                return subprocess.run([sys.executable, script, "--historical"],
                                      cwd=root, capture_output=True, text=True)

            def reject(message):
                result = audit()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)

            result = audit()
            self.assertEqual(result.returncode, 0, result.stderr)
            source = archive / "transfer/source.gilt"
            legacy = source.with_suffix(".proof")
            source.rename(legacy)
            result = audit()
            self.assertEqual(result.returncode, 0, result.stderr)
            shutil.copyfile(legacy, source)
            reject("ambiguous")
            legacy.unlink()
            unknown = archive / "chunks/unknown.proof"
            shutil.copyfile(source, unknown)
            reject("unmapped")
            unknown.unlink()
            for name, field in [
                ("transfer/report.json", "source_sha256"),
                ("chunks/right.chunk.json", "candidate_sha256"),
                ("chunks/global-left.chunk.json", "base_sha256"),
                ("workflow-benchmark.json", "base_sha256"),
            ]:
                report = archive / name
                original = report.read_bytes()
                report.write_text(json.dumps({**json.loads(original), field: "0" * 64}))
                reject(f"stale {field}")
                report.write_bytes(original)
            for chunk in (archive / "chunks").glob("*.chunk.json"):
                original = chunk.read_bytes()
                with self.subTest(chunk=chunk.name):
                    record = json.loads(original)
                    record["candidate_source"] += "\n"
                    chunk.write_text(json.dumps(record))
                    reject(f"{chunk.name}: stale candidate_source")
                chunk.write_bytes(original)
            reversed_source = archive / "chunks/reversed.gilt"
            reversed_source.unlink()
            reject("chunks/reversed.gilt")
            shutil.copyfile(archive / "chunks/merged.gilt", reversed_source)
            source.write_bytes(b"changed")
            reject("transfer/source.gilt")

    def test_only_missing_references_are_reported_and_archives_are_unchanged(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "evidence" / "trial"
            archive.mkdir(parents=True)
            (archive / "result.json").write_bytes(b'{"score": 42}\n')
            (root / "PLAN.md").write_text(
                "`evidence/trial/result.json`\n[old](evidence/old/log.json)\n"
            )
            (root / "docs").mkdir()
            (root / "docs/study.md").write_text("`evidence/missing/`\n")
            result = subprocess.run(
                [sys.executable, Path(__file__).with_name("audit_evidence.py")],
                cwd=root, capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.splitlines(), [
                "PLAN.md:2: stale reference: evidence/old/log.json",
                "docs/study.md:1: stale reference: evidence/missing/",
                "Unchanged evidence files: 1",
            ])
            self.assertEqual(list(archive.iterdir()), [archive / "result.json"])
            self.assertEqual((archive / "result.json").read_bytes(), b'{"score": 42}\n')
