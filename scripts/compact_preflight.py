#!/usr/bin/env python3
"""Validate compact-task references before freezing any measured trial schedule."""
import argparse
import hashlib
import json
from pathlib import Path
import time

import calibration
from calibration_sandbox import probe
from compact_tasks import TASKS, UNSUPPORTED, cases, oracle


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--proof', type=Path, default=Path('target/release/gilt'))
    parser.add_argument('--proof-eval', type=Path, default=Path('target/release/examples/calibration_eval'))
    args = parser.parse_args()
    args.proof = args.proof.resolve()
    args.proof_eval = args.proof_eval.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    # Reuse the sandboxed scalar evaluator, with this suite's mathematical oracle.
    # Source rendering and body boundary validation stay identical to calibration.
    calibration.oracle = oracle
    (args.out/'sandbox.json').write_text(json.dumps(probe(args.toolchain, args.verus), indent=2)+'\n')
    inputs = ['scripts/compact_tasks.py', 'scripts/compact_preflight.py',
              'scripts/calibration.py', 'scripts/calibration_tasks.py',
              'scripts/calibration_sandbox.py', 'scripts/model_transport.py',
              'benchmarks/compact-proof-v1/PROTOCOL.md', 'tools/calibration-dependencies.json']
    hashes = {}
    for name in inputs:
        data = Path(name).read_bytes()
        destination = args.out/'inputs'/name
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(data)
        hashes[name] = hashlib.sha256(data).hexdigest()
    (args.out/'manifest.json').write_text(json.dumps(dict(sources=hashes, unsupported=UNSUPPORTED,
        note='preflight only; not model trials', binary_hashes={str(p): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in [args.proof, args.proof_eval]}), indent=2)+'\n')
    results = []
    started = time.monotonic()
    for task in TASKS:
        for arm in ('proof', 'rust', 'verus'):
            for kind, body in [('reference', task['reference']), ('seed', task['seed'])]:
                try:
                    result = calibration.evaluate(args, task, arm, body, cases(task, hidden=True),
                                                  args.out/f"{task['id']}-{arm}-{kind}")
                    passed = result['accepted'] == (kind == 'reference')
                except (RuntimeError, TimeoutError) as error:
                    result = dict(error=str(error), infrastructure_or_inconclusive=True)
                    passed = False
                results.append(dict(task=task['id'], arm=arm, kind=kind, gate_passed=passed, result=result))
                print(task['id'], arm, kind, passed, flush=True)
                (args.out/'progress.json').write_text(json.dumps(results, indent=2)+'\n')
    summary = dict(passed=all(r['gate_passed'] for r in results), results=results,
                   validation_seconds=time.monotonic()-started)
    (args.out/'summary.json').write_text(json.dumps(summary, indent=2)+'\n')
    if not summary['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
