"""Adversarial checks on a snapshot of retained benchmark evidence."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT/'evidence/assurance-routing-v1'
AUDITOR = ROOT/'scripts/audit_assurance_routing.py'


@unittest.skipUnless((EVIDENCE/'progress.json').exists(), 'retained benchmark evidence required')
class AssuranceAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.storage = tempfile.TemporaryDirectory(prefix='assurance-audit-', dir='/tmp/opencode')
        cls.snapshot = Path(cls.storage.name)/'snapshot'
        # Capture a completed prefix before copying any concurrently growing data.
        progress = json.loads((EVIDENCE/'progress.json').read_text())
        shutil.copytree(EVIDENCE, cls.snapshot)
        cls.write_json(cls.snapshot/'progress.json', progress)

    @classmethod
    def tearDownClass(cls):
        cls.storage.cleanup()

    @staticmethod
    def write_json(path, value):
        temporary = path.with_suffix('.test-tmp')
        temporary.write_text(json.dumps(value))
        temporary.replace(path)  # Never modify the linked original artifact.

    def run_audit(self, mutate=None, optimized=False):
        with tempfile.TemporaryDirectory(dir=self.storage.name) as directory:
            target = Path(directory)/'copy'
            shutil.copytree(self.snapshot, target, copy_function=os.link)
            if mutate:
                mutate(target)
            command = [sys.executable] + (['-O'] if optimized else [])
            return subprocess.run(command+[str(AUDITOR), str(target), '--partial'],
                                  capture_output=True, text=True, timeout=30)

    def test_untampered_prefix_passes(self):
        result = self.run_audit()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_changed_corpus_rejects(self):
        self.assertNotEqual(self.run_audit(lambda p: self.write_json(p/'public.json', [])).returncode, 0)

    def test_duplicate_preflight_rejects(self):
        def mutate(root):
            path = root/'preflight/preflight.json'
            records = json.loads(path.read_text())
            records[-1] = records[0]
            self.write_json(path, records)
        self.assertNotEqual(self.run_audit(mutate).returncode, 0)

    def test_usage_tampering_rejects(self):
        def mutate(root):
            path = next((root/'rust-full').glob('trial-*/attempt-0.transport.json'))
            value = json.loads(path.read_text())
            value['known_usage']['input'] += 1
            self.write_json(path, value)
        self.assertNotEqual(self.run_audit(mutate).returncode, 0)

    def test_prompt_tampering_rejects(self):
        def mutate(root):
            path = next((root/'rust-full').glob('trial-*/attempt-0.prompt.json'))
            value = json.loads(path.read_text())
            value['source']['kernel'] = ''
            self.write_json(path, value)
        self.assertNotEqual(self.run_audit(mutate).returncode, 0)

    def test_disabled_assertions_reject(self):
        self.assertNotEqual(self.run_audit(optimized=True).returncode, 0)


if __name__ == '__main__':
    unittest.main()
