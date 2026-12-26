#!/usr/bin/env python3
"""Retain source-bound crash/retry evidence for both native application engines."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from build_application_engine import build


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', required=True, help='Verus executable')
    parser.add_argument('--rustc', default='rustc')
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    files = ['scripts/application_store.py', 'scripts/build_application_engine.py',
             'scripts/test_application_store.py', 'scripts/validate_application_store.py',
             'scripts/pending_kernel.py', 'scripts/specialize_chains.py',
             'scripts/accounts_kernel.py', 'scripts/calibration_sandbox.py',
             'examples/verus/accounts.rs', 'examples/verus/accounts_rust.rs',
             'examples/verus/pending.rs', 'examples/verus/pending_rust.rs',
             'examples/verus/chains.rs', 'examples/verus/chains_rust.rs',
             'docs/durable-application.md', 'tools/calibration-dependencies.json']
    hashes = {}
    for name in files:
        source = Path(name)
        target = args.out/'inputs'/name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        hashes[name] = hashlib.sha256(source.read_bytes()).hexdigest()
    results = []
    for arm, compiler in [('rust', args.rustc), ('verus', args.verus)]:
        destination = args.out/arm
        destination.mkdir()
        with tempfile.TemporaryDirectory(prefix='durable-application-', dir='/tmp/opencode') as tmp:
            executable = build(Path(tmp)/'build', arm, compiler)
            for source in executable.parent.iterdir():
                if source.suffix in ('.rs', '.json'):
                    shutil.copyfile(source, destination/source.name)
            completed = subprocess.run([sys.executable, '-m', 'unittest', 'discover',
                                        '-s', 'scripts', '-p', 'test_application_store.py', '-v'],
                                       capture_output=True, text=True, timeout=120,
                                       env=dict(os.environ, APPLICATION_ENGINE=str(executable)))
            result = dict(arm=arm, exit=completed.returncode, stdout=completed.stdout,
                          stderr=completed.stderr)
            (destination/'tests.json').write_text(json.dumps(result, indent=2)+'\n')
            results.append(result)
            completed.check_returncode()
    report = dict(kind='native durable application integration; filesystem protocol is tested, not proved',
                  sources=hashes, results=[dict(arm=r['arm'], passed=r['exit'] == 0) for r in results])
    (args.out/'summary.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
