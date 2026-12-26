#!/usr/bin/env python3
"""Build an auditable native replay executable, optionally with full Verus checks."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

from pending_kernel import DRIVER
from specialize_chains import specialize


def build(destination, arm='rust', compiler='rustc'):
    destination = Path(destination).resolve()
    destination.mkdir(parents=True, exist_ok=False)
    suffix = '_rust' if arm == 'rust' else ''
    sources = {f'{name}{suffix}.rs': Path(f'examples/verus/{name}{suffix}.rs').read_text()
               for name in ('accounts', 'pending')}
    sources['engine.rs'] = specialize(arm).replace('fn main() {}', DRIVER)
    for name, text in sources.items():
        (destination/name).write_text(text)
    command = [compiler]
    command += ['--compile', '--triggers-mode', 'silent'] if arm == 'verus' else ['-C', 'overflow-checks=yes']
    command += ['--edition=2021', str(destination/'engine.rs'), '-o', str(destination/'engine')]
    result = subprocess.run(command, capture_output=True, text=True, timeout=120)
    report = dict(arm=arm, command=command, exit=result.returncode,
                  stdout=result.stdout, stderr=result.stderr,
                  sources={name: hashlib.sha256(text.encode()).hexdigest() for name, text in sources.items()})
    (destination/'build.json').write_text(json.dumps(report, indent=2)+'\n')
    result.check_returncode()
    if arm == 'verus' and not re.search(r'verification results:: \d+ verified, 0 errors', result.stdout+result.stderr):
        raise RuntimeError('missing proof success marker')
    report['binary_sha256'] = hashlib.sha256((destination/'engine').read_bytes()).hexdigest()
    (destination/'build.json').write_text(json.dumps(report, indent=2)+'\n')
    return destination/'engine'


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--arm', choices=['rust', 'verus'], default='rust')
    parser.add_argument('--compiler', default='rustc')
    args = parser.parse_args()
    print(build(args.out, args.arm, args.compiler))
