#!/usr/bin/env python3
"""Snapshot assistance engineering screen; no new model requests."""
import argparse
import json
from pathlib import Path
import re
import tempfile
import time

from calibration import checked_body, inputs
from calibration_sandbox import run, probe
from application_changes import sha, body_of, replace_body
from application_calibration import write, evaluate as evaluate_application
from pending_kernel import corpus
import frame_tasks as tasks
from frame_assist import propose

def evaluate(args, task, arm, body, cases, directory):
    started = time.monotonic()
    directory.mkdir(parents=True)
    code = tasks.source(task, arm, body)
    (directory/'candidate.rs').write_text(code)
    with tempfile.TemporaryDirectory(dir='/tmp/opencode') as tmp:
        work = Path(tmp)
        (work/'candidate.rs').write_text(code+tasks.driver(task))
        command = (['/verus/rust_verify', '--compile'] if arm == 'verus' else
                   ['/toolchain/bin/rustc', '-C', 'overflow-checks=yes'])
        built = run(work, command+['--edition=2021', '/work/candidate.rs', '-o', '/work/program'], args.toolchain, args.verus)
        write(directory/'build.json', built)
        text = built['stdout']+built['stderr']
        if built['exit']:
            return dict(accepted=False, diagnostics=text[-12000:], elapsed_ms=(time.monotonic()-started)*1000)
        if arm == 'verus' and not re.search(r'verification results:: \d+ verified, 0 errors', text):
            raise RuntimeError('Missing verification marker')
        executed = run(work, ['/work/program'], args.toolchain, args.verus, stdin=inputs(cases), timeout=10)
        write(directory/'execution.json', executed)
    try:
        actual = [json.loads(x) for x in executed['stdout'].splitlines()]
    except ValueError:
        actual = []
    expected = [tasks.oracle(task, c) for c in cases]
    return dict(accepted=executed['exit'] == 0 and actual == expected,
                diagnostics='' if actual == expected else 'Output mismatch against fixed visible corpus',
                elapsed_ms=(time.monotonic()-started)*1000)


def preflight(args):
    write(args.out/'sandbox.json', probe(args.toolchain, args.verus))
    records = []
    for task in tasks.TASKS:
        for arm in ('rust', 'verus'):
            body = tasks.reference(task, arm)
            result = evaluate(args, task, arm, body, tasks.cases(task, True), args.out/f"reference-{task['id']}-{arm}")
            assert result['accepted'], (task['id'], arm, result)
            seed = evaluate(args, task, arm, 'values', tasks.cases(task, True), args.out/f"seed-{task['id']}-{arm}")
            assert not seed['accepted']
            records.append(dict(task=task['id'], arm=arm, reference=result, seed=seed))
        body = tasks.reference(task, 'verus', frame=False)
        result = evaluate(args, task, 'verus', body, tasks.cases(task, True), args.out/f"missing-{task['id']}")
        generated = propose(body)
        assert generated is not None
        repaired = evaluate(args, task, 'verus', generated, tasks.cases(task, True), args.out/f"assisted-{task['id']}")
        assert repaired['accepted'], repaired
        records.append(dict(task=task['id'], missing=result, assisted=repaired))
    # Deliberately snapshot the mutable output. Equality becomes false after a
    # nonzero element is cleared; the unaugmented algorithm remains correct.
    task = tasks.TASKS[0]
    body = tasks.reference(task, 'verus').replace('let mut i: usize', 'let ghost mutable_snapshot = model(out);\n    let mut i: usize')
    baseline = evaluate(args, task, 'verus', body, tasks.cases(task, True), args.out/'negative-baseline')
    negative = evaluate(args, task, 'verus', propose(body), tasks.cases(task, True), args.out/'negative-generated')
    assert baseline['accepted'] and not negative['accepted']
    text = json.loads((args.out/'negative-generated/build.json').read_text())
    assert re.search(r'verification results:: \d+ verified, [1-9]\d* errors', text['stdout']+text['stderr'])
    write(args.out/'preflight.json', dict(records=records, negative_baseline=baseline, negative_generated=negative))


def positive_controls(args, root):
    records = []
    for condition in ('verus-full', 'verus-interface'):
        for rep in range(2):
            archived = root/condition/f'trial-{rep}-iterative-chains-verus/attempt-0'
            programs = dict(chain=(archived/'source.rs').read_text(), kernel=(archived/'pending.rs').read_text())
            assert (archived/'accounts.rs').read_text() == Path('examples/verus/accounts.rs').read_text()
            body = body_of(programs['chain'], 'process_from', 'verus')
            generated = propose(body)
            assert generated is not None
            destination = args.out/f'known-{condition}-{rep}'
            destination.mkdir()
            baseline = evaluate_application(args, 'verus', programs, corpus(), destination/'baseline')
            augmented = dict(programs, chain=replace_body(programs['chain'], 'process_from', generated, 'verus'))
            repaired = evaluate_application(args, 'verus', augmented, corpus(), destination/'assisted')
            assert not baseline['accepted'] and repaired['accepted']
            records.append(dict(condition=condition, repetition=rep, source=str(archived),
                                baseline=baseline, assisted=repaired,
                                total_ms=baseline['compile_ms']+repaired['compile_ms']+repaired['execution_ms']))
    write(args.out/'known-controls.json', records)


def main():
    if not __debug__:
        raise RuntimeError('Assertions required')
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--known-controls', type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    sources = ['scripts/frame_benchmark.py', 'scripts/frame_tasks.py', 'scripts/frame_assist.py',
               'scripts/calibration.py', 'scripts/calibration_sandbox.py', 'scripts/application_calibration.py',
               'scripts/application_changes.py', 'scripts/pending_kernel.py', 'examples/verus/accounts.rs']
    hashes = {}
    for name in sources:
        text = Path(name).read_text()
        hashes[name] = sha(text)
        path = args.out/'inputs'/name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
    write(args.out/'manifest.json', dict(sources=hashes, kind='engineering preflight; no new model trials'))
    write(args.out/'corpus.json', {t['id']: dict(public=tasks.cases(t), hidden=tasks.cases(t, True)) for t in tasks.TASKS})
    preflight(args)
    if args.known_controls:
        positive_controls(args, args.known_controls)


if __name__ == '__main__':
    main()
