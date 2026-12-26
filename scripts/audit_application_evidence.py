#!/usr/bin/env python3
"""Reconstruct recorded application grades and source provenance from artifacts."""
import argparse
import hashlib
import json
from pathlib import Path
import re

import accounts_kernel
import application_kernel
import chains_kernel
import pending_kernel


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def audit(root):
    summary = json.loads((root/'summary.json').read_text())
    kind = summary['kind']
    module = (pending_kernel if kind.startswith('pending-and-chain') else
              chains_kernel if kind.startswith('chain ') else
              application_kernel if kind.startswith('retry ') else accounts_kernel)
    traces = json.loads((root/'traces.json').read_text())
    _, expected = module.encode(traces)
    assert len(traces) == summary['traces'] and len(expected) == summary['snapshots']
    provenance = {}
    for name, expected_hash in summary['sources'].items():
        path = Path(name)
        candidates = [path]
        if path.suffix == '.rs':
            for arm in ('rust', 'verus'):
                candidates.extend([root/f'reference-{arm}'/path.name,
                                   root/f'reference-{arm}'/'source.rs'])
        actual = next((candidate for candidate in candidates
                       if candidate.is_file() and digest(candidate) == expected_hash), None)
        assert actual is not None, f'frozen source unavailable or modified: {name}'
        provenance[name] = str(actual)
    seen, cases = set(), []
    for result in summary['results']:
        key = (result['arm'], result['case'])
        assert key not in seen
        seen.add(key)
        directory = root/f"{result['case']}-{result['arm']}"
        build = json.loads((directory/'build.json').read_text())
        text = build['stdout'] + build['stderr']
        assert result['compiled'] == (build['exit'] == 0)
        if build['exit']:
            assert result['arm'] == 'verus' and not result['passed']
            assert re.search(r'verification results:: \d+ verified, [1-9]\d* errors', text)
            assert any(marker in text for marker in ('postcondition not satisfied', 'assertion failed',
                       'invariant not satisfied', 'precondition not satisfied', 'possible arithmetic underflow/overflow'))
            cases.append({'arm': key[0], 'case': key[1], 'proof_rejected': True})
            continue
        if result['arm'] == 'verus':
            assert re.search(r'verification results:: \d+ verified, 0 errors', text)
        execution = json.loads((directory/'execution.json').read_text())
        try:
            actual = [list(map(int, line.split())) for line in execution['stdout'].splitlines()]
        except ValueError:
            actual = []
        accepted = execution['exit'] == 0 and actual == expected
        assert accepted == result['passed']
        assert accepted == (result['case'] == 'reference')
        mismatch = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                        min(len(actual), len(expected))) if not accepted else None
        cases.append({'arm': key[0], 'case': key[1], 'native_passed': accepted,
                      'first_mismatch': mismatch, 'exit': execution['exit']})
    assert ('rust', 'reference') in seen and ('verus', 'reference') in seen
    return {'audit': 'passed', 'kind': kind, 'traces': len(traces), 'snapshots': len(expected),
            'source_provenance': provenance, 'cases': cases,
            'boundary': 'Reconstructs recorded grades; does not independently certify SMT or native compilation.'}


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('directories', type=Path, nargs='+')
    parser.add_argument('--write', action='store_true')
    args = parser.parse_args()
    for root in args.directories:
        result = audit(root)
        if args.write:
            (root/'audit.json').write_text(json.dumps(result, indent=2)+'\n')
        print(f"{root}: passed ({result['traces']} traces, {result['snapshots']} snapshots)")
