#!/usr/bin/env python3
"""Fixed fresh-session compact-proof experiment, after matched preflight."""
import argparse
import fcntl
import hashlib
import json
from pathlib import Path
import subprocess
import time

import calibration
from calibration_tasks import source
from compact_tasks import TASKS, UNSUPPORTED, cases, oracle
from model_transport import generate, sum_usage

MODEL = {'providerID': 'openai', 'id': 'gpt-6-astra', 'variant': 'medium'}


def write(path, value):
    temporary = path.with_suffix(path.suffix+'.tmp')
    temporary.write_text(json.dumps(value, indent=2)+'\n')
    temporary.replace(path)


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def schedule():
    arms = ['proof', 'rust', 'verus']
    return [dict(task=task['id'], arm=arm, repetition=rep)
            for rep in range(2) for i, task in enumerate(TASKS)
            for arm in arms[(i+rep) % 3:] + arms[:(i+rep) % 3]]


def usage(directory):
    captures = [json.loads(p.read_text()) for p in directory.glob('attempt-*.transport.json')]
    known = sum_usage([{'usage': c['known_usage']} for c in captures])
    complete = bool(captures) and all(c['usage_complete'] for c in captures)
    return dict(usage=known if complete else None, known_usage=known, usage_complete=complete)


def trial(args, entry):
    directory = args.out/f"trial-{entry['repetition']}-{entry['task']}-{entry['arm']}"
    if directory.exists():
        if (directory/'trial.json').exists():
            result = json.loads((directory/'trial.json').read_text())
            assert all(result[k] == v for k, v in entry.items())
            return result
        result = dict(entry, status='interrupted', attempts=[], success=False,
                      error='Incomplete trial retained; no replacement request', **usage(directory))
        result.update(usage=None, usage_complete=False)
        write(directory/'trial.json', result)
        return result
    directory.mkdir()
    task = next(t for t in TASKS if t['id'] == entry['task'])
    arm = entry['arm']
    body = task['seed']
    attempts = []
    history = []
    result = dict(entry, status='running', success=False, attempts=attempts)
    started = time.monotonic()
    try:
        feedback = calibration.evaluate(args, task, arm, body, cases(task), directory/'initial')
        for index in range(5):
            remaining = 600-(time.monotonic()-started)
            if remaining <= 0:
                raise TimeoutError('trial deadline exceeded')
            syntax = ('Pure expressions, if/else, bool and u64 checked arithmetic, comparisons and short-circuit boolean operators. '
                      'No locals, loops, casts, tuples, arrays or methods. Contracts use mathematical integer arithmetic.' if arm == 'proof'
                      else 'Rust expressions, locals, control flow and integer methods are available. Arithmetic must be safe over every admitted input. '
                           + ('Verus allows checked proof assertions, reveal and invariants; executable arithmetic is machine-width and spec int arithmetic is mathematical.' if arm == 'verus' else 'Rust is compiled with overflow checks enabled.'))
            payload = dict(instructions='Return exactly JSON {"body":"replacement implementation"}. '
                           'No tools, declarations, comments, attributes, string/character literals, unsafe or proof bypasses. '
                           'Do not change signatures/contracts. Satisfy all admitted inputs, not just tests.',
                           arm=arm, requirement=task['requirement'],
                           mathematical_postcondition=task['ensures'], precondition=task['requires'],
                           syntax=syntax, source=source(task, arm, body),
                           examples=[dict(input=c, output=oracle(task, c)) for c in task['examples']],
                           visible_test_policy='256 deterministic boundary-biased generated inputs plus examples; distinct hidden seed and adversarial combinations',
                           feedback=feedback, history=history, attempt=index+1, maximum_proposals=5)
            prompt = json.dumps(payload)
            (directory/f'attempt-{index}.prompt.json').write_text(prompt)
            before = time.monotonic()
            response = generate(args.opencode, MODEL, prompt, min(120, remaining),
                                evidence_path=directory/f'attempt-{index}.transport.json')
            model_ms = (time.monotonic()-before)*1000
            write(directory/f'attempt-{index}.response.json', response)
            try:
                parsed = json.loads(response['text'])
                if not isinstance(parsed, dict) or set(parsed) != {'body'}:
                    raise ValueError('expected only a body field')
                candidate = calibration.checked_body(parsed['body'], arm)
            except (ValueError, TypeError) as error:
                feedback = dict(accepted=False, diagnostics=[dict(code='proposal', message=str(error))])
            else:
                body = candidate
                if time.monotonic()-started >= 600:
                    raise TimeoutError('trial deadline exceeded before grading')
                feedback = calibration.evaluate(args, task, arm, body, cases(task), directory/f'attempt-{index}')
            attempts.append(dict(usage=response['usage'], model_ms=model_ms,
                                 prompt_sha256=digest(prompt), response_sha256=digest(response['text']),
                                 prompt_bytes=len(prompt.encode()), body_bytes=len(body.encode()),
                                 source_bytes=len(source(task, arm, body).encode()), feedback=feedback))
            history.append(dict(response=response['text'], feedback=feedback))
            if feedback['accepted']:
                break
        if time.monotonic()-started >= 600:
            raise TimeoutError('trial deadline exceeded before hidden grading')
        hidden = calibration.evaluate(args, task, arm, body, cases(task, hidden=True), directory/'hidden')
        result.update(status='completed', success=hidden['accepted'], hidden=hidden,
                      final_body_bytes=len(body.encode()), final_source_bytes=len(source(task, arm, body).encode()))
    except (RuntimeError, TimeoutError, subprocess.TimeoutExpired) as error:
        result.update(status='blocked', error=str(error))
    result.update(usage(directory))
    result['elapsed_ms'] = (time.monotonic()-started)*1000
    write(directory/'trial.json', result)
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--preflight', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--proof', type=Path, default=Path('target/release/gilt'))
    parser.add_argument('--proof-eval', type=Path, default=Path('target/release/examples/calibration_eval'))
    parser.add_argument('--opencode', default='/home/razze/.opencode/bin/opencode')
    parser.add_argument('--resume', action='store_true')
    args = parser.parse_args()
    args.proof, args.proof_eval = args.proof.resolve(), args.proof_eval.resolve()
    preflight = json.loads((args.preflight/'summary.json').read_text())
    assert preflight['passed'] and len(preflight['results']) == 24
    prior = json.loads((args.preflight/'manifest.json').read_text())
    for name, expected in prior['sources'].items():
        assert hashlib.sha256(Path(name).read_bytes()).hexdigest() == expected
    for name, expected in prior['binary_hashes'].items():
        assert hashlib.sha256(Path(name).read_bytes()).hexdigest() == expected
    calibration.oracle = oracle
    if not args.resume:
        args.out.mkdir(parents=True, exist_ok=False)
    with (args.out/'.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if not args.resume:
            hashes = dict(prior['sources'])
            hashes['scripts/compact_trials.py'] = digest(Path(__file__).read_text())
            for name in hashes:
                target = args.out/'inputs'/name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(Path(name).read_bytes())
            write(args.out/'manifest.json', dict(sources=hashes, schedule=schedule(), model=MODEL,
                  unsupported=UNSUPPORTED, preflight=str(args.preflight),
                  preflight_summary_sha256=digest((args.preflight/'summary.json').read_text()),
                  binary_hashes=prior['binary_hashes']))
            write(args.out/'corpus.json', {t['id']: dict(public=cases(t), hidden=cases(t, hidden=True)) for t in TASKS})
        else:
            manifest = json.loads((args.out/'manifest.json').read_text())
            assert manifest['schedule'] == schedule() and manifest['model'] == MODEL
            for name, expected in manifest['sources'].items():
                assert hashlib.sha256(Path(name).read_bytes()).hexdigest() == expected
        trials = []
        for entry in schedule():
            result = trial(args, entry)
            trials.append(result)
            write(args.out/'progress.json', trials)
            print(entry, result['status'], result['success'], len(result['attempts']), flush=True)
        write(args.out/'summary.json', dict(trials=trials, unsupported=UNSUPPORTED, model=MODEL,
                                          note='Bounded same-system scalar experiment; decision requires retained-artifact audit'))


if __name__ == '__main__':
    main()
