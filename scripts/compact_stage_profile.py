#!/usr/bin/env python3
"""Supplemental reference timing; not retrospective stage timings of model trials."""
import argparse
import hashlib
import json
from pathlib import Path
import time

import calibration
from compact_tasks import TASKS, cases, oracle


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--preflight', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--proof', type=Path, default=Path('target/release/gilt'))
    parser.add_argument('--proof-eval', type=Path, default=Path('target/release/examples/calibration_eval'))
    args = parser.parse_args()
    args.proof, args.proof_eval = args.proof.resolve(), args.proof_eval.resolve()
    manifest = json.loads((args.preflight/'manifest.json').read_text())
    for name, expected in manifest['sources'].items():
        assert hashlib.sha256(Path(name).read_bytes()).hexdigest() == expected
    for name, expected in manifest['binary_hashes'].items():
        assert hashlib.sha256(Path(name).read_bytes()).hexdigest() == expected
    args.out.mkdir(parents=True, exist_ok=False)
    original_sandbox = calibration.sandbox
    original_host = calibration.subprocess.run
    stages = []

    def sandbox(work, command, *positional, **keywords):
        started = time.perf_counter_ns()
        result = original_sandbox(work, command, *positional, **keywords)
        kind = 'compile-and-proof' if command[0] == '/verus/rust_verify' else (
            'compile' if command[0] == '/toolchain/bin/rustc' else 'execution-and-sandbox')
        stages.append(dict(stage=kind, ms=(time.perf_counter_ns()-started)/1_000_000))
        return result

    def host(command, *positional, **keywords):
        started = time.perf_counter_ns()
        result = original_host(command, *positional, **keywords)
        stages.append(dict(stage='proof-and-process', ms=(time.perf_counter_ns()-started)/1_000_000))
        return result

    calibration.oracle = oracle
    calibration.sandbox = sandbox
    calibration.subprocess.run = host
    records = []
    for repetition in range(3):
        for index, task in enumerate(TASKS):
            arms = ['proof', 'rust', 'verus']
            rotation = (repetition+index) % 3
            for arm in arms[rotation:] + arms[:rotation]:
                stages.clear()
                result = calibration.evaluate(args, task, arm, task['reference'], cases(task, hidden=True),
                    args.out/f"{repetition}-{task['id']}-{arm}")
                assert result['accepted']
                records.append(dict(task=task['id'], arm=arm, repetition=repetition,
                                    stages=list(stages), evaluator_ms=result['elapsed_ms']))
    report = dict(kind='supplemental reference stage timing, no model requests', records=records,
                  source_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  preflight_manifest_sha256=hashlib.sha256((args.preflight/'manifest.json').read_bytes()).hexdigest(),
                  limitations=['not timings of the original model proposals',
                               'process/sandbox startup included; not a microbenchmark of generated arithmetic',
                               'Verus compilation and proof combined by its CLI',
                               'authoring/setup effort not a controlled human-hours measurement'])
    (args.out/'summary.json').write_text(json.dumps(report, indent=2)+'\n')
    print(f'Validated and profiled {len(records)} reference evaluations.')


if __name__ == '__main__':
    main()
