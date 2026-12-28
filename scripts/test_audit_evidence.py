from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class EvidenceAudit(unittest.TestCase):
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
