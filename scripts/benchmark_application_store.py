#!/usr/bin/env python3
"""Fixed-size local scaling probe; not a language or agent-productivity trial."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile
import time

from application_store import NativeEngine, Store
from build_application_engine import build

SIZES = [0, 16, 64, 256]
REPETITIONS = 3
ACCOUNTS = [[1, 0, 10000], [1, 0, 0]]


def events(index):
    return [[[index+1, 0, 0, 0, 1, 1, 1], False]]


def expected(count):
    # Independently construct the whole observed state for one-direction payments.
    codes = [1, 0] if count else [0]
    history = [v for i in range(count) for v in [i+1, 0, 0, 0, 1, 1, 1]]
    return codes + [2, 1, count, 10000, 0, 0, 1, 0, count, 0, 0, count] + history + [count] + [1]*count


def timed(call):
    start = time.perf_counter_ns()
    result = call()
    return result, (time.perf_counter_ns()-start)/1_000_000


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', required=True)
    parser.add_argument('--rustc', default='rustc')
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    sources = ['scripts/benchmark_application_store.py', 'scripts/application_store.py',
               'scripts/build_application_engine.py', 'scripts/pending_kernel.py',
               'scripts/specialize_chains.py', 'scripts/accounts_kernel.py',
               'scripts/calibration_sandbox.py']
    sources += [f'examples/verus/{module}{suffix}.rs' for module in ('accounts', 'pending', 'chains')
                for suffix in ('', '_rust')]
    hashes = {}
    for name in sources:
        target = args.out/'inputs'/name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(name, target)
        hashes[name] = hashlib.sha256(target.read_bytes()).hexdigest()
    manifest = dict(sizes=SIZES, repetitions=REPETITIONS, sources=hashes,
                    workload='one successful ordinary transfer per durable batch, amount 1, two accounts',
                    order='rust then verus, ascending sizes, three fresh directory copies at each size',
                    timing='copy/setup excluded; recovery includes lock/fsync/replay; submit includes subprocess/full replay/fsync; retry uses open handle',
                    caveats=['warm caches', 'local filesystem only', 'default compiler optimization flags',
                             'not a statistically controlled language comparison', 'no model trials'],
                    platform=platform.platform(), python=platform.python_version(),
                    cpu_count=os.cpu_count(),
                    filesystem=subprocess.run(['findmnt', '-T', '/tmp/opencode', '-n', '-o', 'FSTYPE,OPTIONS'],
                                              capture_output=True, text=True).stdout.strip())
    (args.out/'manifest.json').write_text(json.dumps(manifest, indent=2)+'\n')
    rows = []
    for arm, compiler in [('rust', args.rustc), ('verus', args.verus)]:
        with tempfile.TemporaryDirectory(prefix='store-scaling-', dir='/tmp/opencode') as tmp:
            root = Path(tmp)
            executable = build(root/'build', arm, compiler)
            shutil.copyfile(root/'build/build.json', args.out/f'build-{arm}.json')
            engine = NativeEngine(executable)
            base = root/'base'
            base.mkdir()
            with Store(base, engine) as store:
                assert store.initialize(ACCOUNTS) == expected(0)
            previous = 0
            for count in SIZES:
                with Store(base, engine) as store:
                    for i in range(previous, count):
                        assert store.submit(f'batch-{i}', events(i)) == expected(i+1)
                previous = count
                journal_bytes = sum(p.stat().st_size for p in base.glob('*.json'))
                for repetition in range(REPETITIONS):
                    directory = root/f'case-{count}-{repetition}'
                    shutil.copytree(base, directory)
                    store, recovery_ms = timed(lambda: Store(directory, engine))
                    with store:
                        assert store.snapshot() == expected(count)
                        result, submit_ms = timed(lambda: store.submit(f'batch-{count}', events(count)))
                        assert result == expected(count+1)
                        retry, retry_ms = timed(lambda: store.submit(f'batch-{count}', events(count)))
                        assert retry == result and len(store.records) == count+2
                    batches = [[]] + [events(i) for i in range(count)]
                    output, replay_ms = timed(lambda: engine.replay(ACCOUNTS, batches))
                    assert output[-1] == expected(count)
                    rows.append(dict(arm=arm, prior_batches=count, repetition=repetition,
                                     recovery_ms=recovery_ms, submit_ms=submit_ms, retry_ms=retry_ms,
                                     native_replay_ms=replay_ms, journal_bytes=journal_bytes))
                    (args.out/'samples.json').write_text(json.dumps(rows, indent=2)+'\n')
                    shutil.rmtree(directory)
    summary = []
    for arm in ('rust', 'verus'):
        for count in SIZES:
            selected = [r for r in rows if r['arm'] == arm and r['prior_batches'] == count]
            summary.append(dict(arm=arm, prior_batches=count, journal_bytes=selected[0]['journal_bytes'],
                                **{field: statistics.median(r[field] for r in selected)
                                   for field in ('recovery_ms', 'submit_ms', 'retry_ms', 'native_replay_ms')}))
    (args.out/'summary.json').write_text(json.dumps(summary, indent=2)+'\n')
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
