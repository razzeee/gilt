#!/usr/bin/env python3
"""Frozen two-module Rust/Verus application change calibration."""
import argparse
import fcntl
import json
from pathlib import Path
import re
import subprocess
import tempfile
import time

from application_changes import (apply_proposal, body_of, chunk, iterative_chains,
                                 merge, reverse_reservations, sha, structural_check)
from application_tasks import TASKS, PUBLIC, bases, reference, seed
from calibration_sandbox import probe, run
from model_transport import generate, sum_usage
from pending_kernel import DRIVER, corpus, encode

MODEL = {'providerID': 'openai', 'id': 'gpt-6-astra', 'variant': 'medium'}
INPUTS = [
    'scripts/application_calibration.py', 'scripts/application_tasks.py',
    'scripts/application_changes.py', 'scripts/pending_kernel.py',
    'scripts/specialize_chains.py', 'scripts/calibration.py',
    'scripts/calibration_sandbox.py', 'scripts/model_transport.py',
    'scripts/accounts_kernel.py', 'examples/verus/accounts.rs',
    'examples/verus/accounts_rust.rs', 'examples/verus/pending.rs',
    'examples/verus/pending_rust.rs', 'examples/verus/chains.rs',
    'examples/verus/chains_rust.rs', 'benchmarks/application-v2/PROTOCOL.md',
    'benchmarks/application-v2/SEMANTICS.md', 'benchmarks/application-v2/PENDING.md',
    'tools/calibration-dependencies.json',
]


def write(path, value):
    path = Path(path)
    temporary = path.with_suffix(path.suffix+'.tmp')
    temporary.write_text(json.dumps(value, indent=2)+'\n')
    temporary.replace(path)


def evaluate(args, arm, programs, traces, destination, deadline=None):
    destination.mkdir()
    start = time.monotonic()
    def allowance(limit):
        remaining = limit if deadline is None else deadline-time.monotonic()
        if remaining <= 0:
            raise TimeoutError('trial deadline exceeded')
        return min(limit, remaining)
    suffix = '_rust' if arm == 'rust' else ''
    files = {'source.rs': programs['chain'], f'pending{suffix}.rs': programs['kernel'],
             f'accounts{suffix}.rs': Path(f'examples/verus/accounts{suffix}.rs').read_text()}
    stdin, expected = encode(traces)
    with tempfile.TemporaryDirectory(prefix='app-trial-', dir='/tmp/opencode') as directory:
        work = Path(directory)
        for name, source in files.items():
            (destination/name).write_text(source)
            if name == 'source.rs':
                assert source.count('fn main() {}') == 1
                source = source.replace('fn main() {}', DRIVER)
            (work/name).write_text(source)
        command = (['/verus/rust_verify', '--compile', '--triggers-mode', 'silent'] if arm == 'verus'
                   else ['/toolchain/bin/rustc', '-C', 'overflow-checks=yes'])
        command += ['--edition=2021', '/work/source.rs', '-o', '/work/program']
        built = run(work, command, args.toolchain, args.verus, timeout=allowance(45))
        compile_ms = (time.monotonic()-start)*1000
        write(destination/'build.json', built)
        text = built['stdout']+built['stderr']
        if built['exit']:
            return {'accepted': False, 'proof': False if arm == 'verus' else None,
                    'compiled': False, 'compile_ms': compile_ms,
                    'diagnostics': [{'kind': 'compile-or-proof', 'message': text[-12000:]}]}
        if arm == 'verus' and not re.search(r'verification results:: \d+ verified, 0 errors', text):
            raise RuntimeError('missing verifier success marker')
        runtime_start = time.monotonic()
        executed = run(work, ['/work/program'], args.toolchain, args.verus,
                       stdin=stdin, timeout=allowance(10))
        execution_ms = (time.monotonic()-runtime_start)*1000
        write(destination/'execution.json', executed)
    try:
        actual = [list(map(int, line.split())) for line in executed['stdout'].splitlines()]
    except ValueError:
        actual = []
    accepted = executed['exit'] == 0 and actual == expected
    diagnostics = []
    if not accepted:
        mismatch = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                        min(len(actual), len(expected)))
        diagnostics.append({'kind': 'behavior', 'snapshot': mismatch, 'exit': executed['exit'],
                            'expected': expected[mismatch] if mismatch < len(expected) else None,
                            'actual': actual[mismatch] if mismatch < len(actual) else None})
    return {'accepted': accepted, 'compiled': True, 'proof': True if arm == 'verus' else None,
            'compile_ms': compile_ms, 'execution_ms': execution_ms,
            'snapshots': len(expected), 'diagnostics': diagnostics}


def schedule():
    return [{'task': task['id'], 'arm': arm, 'repetition': repetition}
            for repetition in range(2) for i, task in enumerate(TASKS)
            for arm in (['rust', 'verus'] if (repetition+i) % 2 == 0 else ['verus', 'rust'])]


def freeze(args):
    hashes = {}
    for name in INPUTS:
        data = Path(name).read_text()
        hashes[name] = sha(data)
        copy = args.out/'inputs'/name
        copy.parent.mkdir(parents=True, exist_ok=True)
        copy.write_text(data)
    write(args.out/'manifest.json', {'files': hashes, 'model': MODEL, 'tasks': TASKS,
          'schedule': schedule(), 'limits': {'requests': 5, 'request_seconds': 120, 'trial_seconds': 600},
          'unsupported': [{'task': t['id'], 'arm': 'proof-lang', 'repetition': r,
                           'reason': 'application collections, loops and state unsupported'}
                          for t in TASKS for r in range(2)]})
    write(args.out/'public.json', PUBLIC)
    write(args.out/'hidden.json', corpus())


def preflight(args):
    write(args.out/'sandbox.json', probe(args.toolchain, args.verus))
    records = []
    hidden = corpus()
    for arm in ('rust', 'verus'):
        base = bases(arm)
        for task in TASKS:
            correct = reference(base, task, arm)
            result = evaluate(args, arm, correct, hidden, args.out/f"reference-{task['id']}-{arm}")
            assert result['accepted'] and structural_check(task['id'], correct, arm), (arm, task, result)
            records.append({'arm': arm, 'task': task['id'], 'kind': 'reference', 'result': result})
            if task['kind'] == 'repair':
                result = evaluate(args, arm, seed(base, task, arm), hidden, args.out/f"seed-{task['id']}-{arm}")
                assert not result['accepted'], (arm, task)
                if arm == 'rust':
                    assert result['compiled'], result
                else:
                    assert result['proof'] is False, result
                records.append({'arm': arm, 'task': task['id'], 'kind': 'seed', 'result': result})
        chunks = [chunk(base, 'kernel::reservation_total', reverse_reservations(arm)),
                  chunk(base, 'chain::process_from', iterative_chains(arm))]
        allowed = [c['target'] for c in chunks]
        combined = merge(base, chunks, allowed, arm)
        assert combined == merge(base, list(reversed(chunks)), allowed, arm)
        result = evaluate(args, arm, combined, hidden, args.out/f'composition-{arm}')
        assert result['accepted'], result
        for invalid in [[chunks[0], chunks[0]], [dict(chunks[0], body='0')],
                        [dict(chunks[0], base_sha256={})]]:
            try:
                merge(base, invalid, allowed, arm)
            except ValueError:
                pass
            else:
                raise AssertionError('invalid chunk accepted')
        write(args.out/f'chunks-{arm}.json', chunks)
        records.append({'arm': arm, 'kind': 'composition', 'result': result,
                        'order_independent': True, 'invalid_chunks_rejected': True})
    write(args.out/'preflight.json', records)


def measurements(directory):
    captured = [json.loads(path.read_text()) for path in sorted(directory.glob('attempt-*.transport.json'))]
    known = sum_usage([{'usage': item['known_usage']} for item in captured])
    return known, bool(captured) and all(item['usage_complete'] for item in captured)


def prompt_for(task, arm, programs, feedback, history, attempt):
    requirements = '\n'.join(Path(p).read_text() for p in
                             ['benchmarks/application-v2/SEMANTICS.md', 'benchmarks/application-v2/PENDING.md'])
    suffix = '_rust' if arm == 'rust' else ''
    return json.dumps({
        'instruction': 'Return exactly JSON {"bodies":{"file::function":"replacement body"}}. '
            'Only the listed targets may change. No tools, declarations, comments, attributes, '
            'string/character literals, unsafe or proof bypasses. Each body must be nonempty ASCII '
            'and at most 24000 characters. Contracts/signatures/spec helpers remain host-owned. '
            'Each replacement overwrites that body in the displayed current program; '
            'previous edits to other bodies remain. '
            'A passing example does not discharge the change request.',
        'arm': arm, 'task': task, 'requirements': requirements,
        'source': programs,
        'dependency_accounts': Path(f'examples/verus/accounts{suffix}.rs').read_text(),
        'api_inventory': {
            'modules': 'kernel is imported as application inside chain; accounts is immutable inside kernel',
            'exec': {name: re.findall(r'pub fn (\w+)\(', code) for name, code in programs.items()},
            'proof_helpers': re.findall(r'proof fn (\w+)\(', programs['kernel']) if arm == 'verus' else [],
            'notes': 'Vec len/index/push are available; Verus uses Vec.set for indexed updates. '
                     'Verus may use checked proof blocks, assertions, reveal, loop invariants and decreases. '
                     'No unsupported min/max helpers are needed. All counters are u128. '
                     'The supplied specification functions describe prefix/batch state and result codes.'},
        'public_traces': PUBLIC, 'feedback': feedback, 'history': history,
        'attempt': attempt+1, 'maximum_requests': 5,
    })


def trial(args, entry):
    task = next(t for t in TASKS if t['id'] == entry['task'])
    arm = entry['arm']
    directory = args.out/f"trial-{entry['repetition']}-{task['id']}-{arm}"
    if directory.exists():
        if (directory/'trial.json').exists():
            record = json.loads((directory/'trial.json').read_text())
            assert all(record[k] == v for k, v in entry.items())
            return record
        known, _ = measurements(directory)
        captured = []
        for path in sorted(directory.glob('attempt-*.response.json')):
            response = json.loads(path.read_text())
            index = int(path.name.split('-')[1].split('.')[0])
            prompt = (directory/f'attempt-{index}.prompt.json').read_text()
            captured.append({'usage': response['usage'], 'prompt_sha256': sha(prompt),
                             'response_sha256': sha(response['text']), 'feedback': None,
                             'model_ms': None, 'recovered_index': index})
        record = dict(entry, status='infrastructure-interrupted', attempts=captured,
                      usage=None, known_usage=known, usage_complete=False,
                      error='Existing incomplete trial preserved after controller interruption; no replacement request')
        write(directory/'trial.json', record)
        return record
    directory.mkdir()
    starting = seed(bases(arm), task, arm)
    programs = starting
    attempts, history = [], []
    record = dict(entry, attempts=attempts)
    started = time.monotonic()
    deadline = started+600
    try:
        feedback = evaluate(args, arm, programs, PUBLIC, directory/'initial', deadline)
        for attempt in range(5):
            remaining = deadline-time.monotonic()
            if remaining <= 0:
                raise TimeoutError('trial deadline exceeded')
            prompt = prompt_for(task, arm, programs, feedback, history, attempt)
            (directory/f'attempt-{attempt}.prompt.json').write_text(prompt)
            model_start = time.monotonic()
            response = generate(args.opencode, MODEL, prompt, min(120, remaining),
                                evidence_path=directory/f'attempt-{attempt}.transport.json')
            model_ms = (time.monotonic()-model_start)*1000
            write(directory/f'attempt-{attempt}.response.json', response)
            try:
                proposed = json.loads(response['text'])
                programs = apply_proposal(programs, proposed, task['allowed'], arm)
            except (ValueError, TypeError) as error:
                feedback = {'accepted': False, 'diagnostics': [{'kind': 'proposal', 'message': str(error)}]}
            else:
                feedback = evaluate(args, arm, programs, PUBLIC, directory/f'attempt-{attempt}', deadline)
                structural = structural_check(task['id'], programs, arm)
                if not structural:
                    feedback['accepted'] = False
                    feedback['diagnostics'].append({'kind': 'structure', 'message': 'Requested traversal/iterative refactor is not structurally evident'})
            attempts.append({'usage': response['usage'], 'prompt_sha256': sha(prompt),
                             'response_sha256': sha(response['text']), 'model_ms': model_ms,
                             'feedback': feedback})
            history.append({'response': response['text'], 'feedback': feedback})
            if feedback['accepted']:
                break
        hidden = evaluate(args, arm, programs, corpus(), directory/'hidden', deadline)
        structure = structural_check(task['id'], programs, arm)
        changed = programs != starting
        success = hidden['accepted'] and structure and (changed or task['kind'] != 'refactor')
        record.update(status='completed', hidden=hidden, structural=structure, changed=changed,
                      success=success, visible_success=feedback['accepted'])
    except (RuntimeError, TimeoutError, subprocess.TimeoutExpired) as error:
        record.update(status='infrastructure-blocked', error=str(error))
    known, complete = measurements(directory)
    record.update(usage=known if complete else None, known_usage=known, usage_complete=complete,
                  elapsed_ms=(time.monotonic()-started)*1000)
    write(directory/'trial.json', record)
    return record


def trials(args):
    if not (args.out/'transport-probe.json').exists():
        if (args.out/'transport-probe-metadata.json').exists():
            raise RuntimeError('Existing incomplete transport probe requires inspection; refusing duplicate request')
        probe_response = generate(args.opencode, MODEL, 'Return exactly JSON: {"ready":true}', 120,
                                  evidence_path=args.out/'transport-probe-metadata.json')
        assert json.loads(probe_response['text']) == {'ready': True}
        write(args.out/'transport-probe.json', probe_response)
    records = []
    for entry in schedule():
        record = trial(args, entry)
        records.append(record)
        write(args.out/'progress.json', records)
        print(entry, record['status'], len(record['attempts']), record.get('success'), flush=True)
    totals = []
    for arm in ('rust', 'verus'):
        selected = [r for r in records if r['arm'] == arm]
        known = sum_usage([{'usage': r['known_usage']} for r in selected])
        complete = all(r['usage_complete'] for r in selected)
        totals.append({'arm': arm, 'trials': len(selected), 'successes': sum(r.get('success', False) for r in selected),
                       'proposals': sum(len(r['attempts']) for r in selected), 'usage_complete': complete,
                       'usage': known if complete else None, 'known_usage': known})
    write(args.out/'summary.json', {'model': MODEL, 'totals': totals, 'trials': records,
          'unsupported': json.loads((args.out/'manifest.json').read_text())['unsupported'],
          'scope': 'Assistant-authored application calibration; no independent effectiveness claim'})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--trials', action='store_true')
    parser.add_argument('--resume', action='store_true')
    parser.add_argument('--opencode', default='/home/razze/.opencode/bin/opencode')
    args = parser.parse_args()
    if not args.resume:
        args.out.mkdir(parents=True, exist_ok=False)
    with (args.out/'.controller.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if args.resume:
            manifest = json.loads((args.out/'manifest.json').read_text())
            assert all(sha(Path(name).read_text()) == digest for name, digest in manifest['files'].items())
            assert (args.out/'preflight.json').exists()
        else:
            freeze(args)
            preflight(args)
        if args.trials:
            trials(args)


if __name__ == '__main__':
    main()
