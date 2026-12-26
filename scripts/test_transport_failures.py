import json
import subprocess
import unittest
import tempfile
from pathlib import Path
from types import SimpleNamespace
from contextlib import redirect_stdout
import io
from unittest.mock import patch

from model_transport import generate, failure_evidence, TransportFailure


class FailureEvidenceTests(unittest.TestCase):
    def test_retry_failure_keeps_session_and_original_error(self):
        messages = [
            {"id": "failed", "finish": "error", "content": [{"type": "reasoning", "text": "private"}]},
            {"id": "retry", "finish": "stop", "tokens": {
                "input": 3, "output": 2, "reasoning": 1,
                "cache": {"read": 4, "write": 0}}, "content": []},
        ]

        def run(command, **kwargs):
            path = command[3]
            if path == '/api/session':
                result = {"data": {"id": "session-test"}}
            elif '/message?' in path:
                result = {"data": messages}
            elif path.endswith('/interrupt'):
                raise subprocess.TimeoutExpired(command, 10)
            else:
                result = None
            return subprocess.CompletedProcess(command, 0, json.dumps(result), '')

        with patch('model_transport.subprocess.run', side_effect=run):
            with self.assertRaises(RuntimeError) as caught:
                generate('unused', {}, 'proposal', session_root=tempfile.gettempdir())
        self.assertIn('expected exactly one assistant', str(caught.exception))
        evidence = caught.exception.evidence
        self.assertEqual(evidence['session_id'], 'session-test')
        self.assertFalse(evidence['usage_complete'])
        self.assertEqual(evidence['known_usage']['input'], 3)
        self.assertNotIn('private', json.dumps(evidence))
        self.assertIn('cleanup_error', evidence)

    def test_missing_or_invalid_usage_is_not_counted_as_zero_measurement(self):
        evidence = failure_evidence('session-test', [
            {'tokens': None}, {'tokens': {'cache': None}},
            {'tokens': {'input': True, 'output': 0, 'reasoning': 0,
                        'cache': {'read': 0, 'write': 0}}},
        ])
        self.assertFalse(evidence['usage_complete'])
        self.assertEqual([m['usage'] for m in evidence['messages']], [None]*3)

    def test_session_is_persisted_before_request_and_timeout_is_preserved(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'transport.json'
            def run(command, **kwargs):
                endpoint = command[3]
                if endpoint == '/api/session':
                    return subprocess.CompletedProcess(command, 0, json.dumps({'data': {'id': 'session-test'}}), '')
                if endpoint.endswith('/prompt'):
                    self.assertEqual(json.loads(path.read_text())['session_id'], 'session-test')
                    raise subprocess.TimeoutExpired(command, 5)
                return subprocess.CompletedProcess(command, 0, '', '')
            with patch('model_transport.subprocess.run', side_effect=run):
                with self.assertRaises(TransportFailure) as caught:
                    generate('unused', {}, 'proposal', evidence_path=path, session_root=directory)
            evidence = json.loads(path.read_text())
            self.assertEqual(evidence, caught.exception.evidence)
            self.assertEqual(evidence['error_type'], 'TimeoutExpired')
            self.assertFalse(evidence['usage_complete'])

    def test_ledger_summary_marks_failed_consumption_unknown(self):
        import ledger_experiment as ledger
        with tempfile.TemporaryDirectory() as directory:
            args = SimpleNamespace(out=Path(directory), resume=False, opencode='unused')
            base = Path('examples/verus/ledger.rs').read_text()
            def fail(*args, evidence_path, **kwargs):
                evidence = failure_evidence('session-test', [{'id': 'failed'}])
                Path(evidence_path).write_text(json.dumps(evidence))
                raise TransportFailure('transport failed', evidence)
            with patch.object(ledger, 'TASKS', ledger.TASKS[:1]), \
                 patch.object(ledger, 'evaluate', return_value={'accepted': False, 'diagnostics': []}), \
                 patch.object(ledger, 'generate', side_effect=fail), redirect_stdout(io.StringIO()):
                ledger.trials(args, {'rust': base, 'verus': base})
            summary = json.loads((args.out/'summary.json').read_text())
            for record in summary['trials'] + summary['totals']:
                self.assertIsNone(record['usage'])
                self.assertFalse(record['usage_complete'])
                self.assertEqual(record['known_usage']['input'], 0)


if __name__ == '__main__':
    unittest.main()
