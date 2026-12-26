#!/usr/bin/env python3
"""Frozen fresh proposal collection; bounded checked assistance on failures only."""
import argparse
import fcntl
import json
from pathlib import Path
import re
import subprocess
import time

from application_calibration import write
from application_changes import sha
from calibration import checked_body
from frame_benchmark import evaluate
from frame_assist import propose
import frame_tasks as tasks
from model_transport import generate, sum_usage

MODEL = dict(providerID='openai', id='gpt-6-astra', variant='medium')
FILES = ['scripts/collect_proof_failures.py', 'scripts/frame_benchmark.py',
         'scripts/frame_assist.py', 'scripts/frame_tasks.py', 'scripts/calibration.py',
         'scripts/calibration_tasks.py', 'scripts/calibration_sandbox.py',
         'scripts/model_transport.py', 'scripts/application_calibration.py',
         'scripts/application_changes.py', 'benchmarks/proof-failure-collection-v1.md']


def classification(result, directory):
    if result['accepted']:
        return 'accepted'
    build = json.loads((directory/'build.json').read_text())
    if build['exit']:
        text = build['stdout']+build['stderr']
        return 'proof-failure' if re.search(r'verification results:: \d+ verified, [1-9]\d* errors', text) else 'compiler-or-infrastructure-failure'
    return 'behavior-failure'


def trial(args, task, rep):
    directory = args.out/f"{rep}-{task['id']}"
    directory.mkdir()
    started = time.monotonic()
    body, history, attempts = 'values', [], []
    result = dict(task=task['id'], repetition=rep, attempts=attempts, success=False)
    try:
        feedback = evaluate(args, task, 'verus', body, tasks.cases(task), directory/'initial')
        for index in range(3):
            prompt = dict(instruction='Return exactly JSON {"body":"replacement"}. Change only the body. '
                'No tools, declarations, comments, attributes, unsafe or proof bypasses. '
                'Implement an iterative while loop and preserve the generation field.',
                requirement=task['requirement'], source=tasks.source(task, 'verus', body),
                syntax='Verus: Vec.set for indexed updates; ghost snapshots, checked proof blocks, assertions, loop invariants and decreases are allowed. Contracts/specifications are immutable.',
                examples=[dict(input=c, output=tasks.oracle(task,c)) for c in tasks.cases(task)[:4]],
                feedback=feedback, history=history, attempt=index+1, maximum_proposals=3)
            text = json.dumps(prompt)
            (directory/f'{index}.prompt.json').write_text(text)
            before = time.monotonic()
            response = generate(args.opencode, MODEL, text, 120, evidence_path=directory/f'{index}.transport.json')
            write(directory/f'{index}.response.json', response)
            record = dict(model_ms=(time.monotonic()-before)*1000, usage=response['usage'],
                          prompt_sha256=sha(text), response_sha256=sha(response['text']), automatic=None)
            attempts.append(record)
            try:
                parsed = json.loads(response['text'])
                if not isinstance(parsed, dict) or set(parsed) != {'body'}:
                    raise ValueError('expected only body')
                body = checked_body(parsed['body'], 'verus')
            except (ValueError, TypeError) as error:
                feedback = dict(accepted=False, diagnostics=str(error))
                record.update(kind='proposal-error', feedback=feedback)
            else:
                feedback = evaluate(args, task, 'verus', body, tasks.cases(task), directory/f'{index}-original')
                record.update(kind=classification(feedback, directory/f'{index}-original'), original=feedback)
                if not feedback['accepted']:
                    generated = propose(body)
                    if generated is not None:
                        automatic = evaluate(args, task, 'verus', generated, tasks.cases(task), directory/f'{index}-automatic')
                        record['automatic'] = automatic
                        if automatic['accepted']:
                            body, feedback = generated, automatic
                if not re.search(r'\bwhile\b', body):
                    feedback = dict(feedback, accepted=False, diagnostics='An iterative while loop is required')
                record['feedback'] = feedback
            history.append(dict(response=response['text'], feedback=feedback))
            if feedback['accepted']:
                break
        hidden = evaluate(args, task, 'verus', body, tasks.cases(task, True), directory/'hidden')
        result.update(status='completed', hidden=hidden,
                      success=hidden['accepted'] and bool(re.search(r'\bwhile\b', body)))
    except (RuntimeError, TimeoutError, subprocess.TimeoutExpired) as error:
        result.update(status='blocked', error=str(error))
    captures = [json.loads(p.read_text()) for p in directory.glob('*.transport.json')]
    known = sum_usage([dict(usage=c['known_usage']) for c in captures])
    complete = bool(captures) and all(c['usage_complete'] for c in captures)
    result.update(usage=known if complete else None, known_usage=known, usage_complete=complete,
                  elapsed_ms=(time.monotonic()-started)*1000)
    write(directory/'trial.json', result)
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--opencode', default='/home/razze/.opencode/bin/opencode')
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    with (args.out/'.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        hashes = {}
        for name in FILES:
            text = Path(name).read_text()
            hashes[name] = sha(text)
            destination = args.out/'inputs'/name
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_text(text)
        write(args.out/'manifest.json', dict(sources=hashes, model=MODEL,
              schedule=[dict(task=t['id'], repetition=r) for r in range(2) for t in tasks.TASKS]))
        # Revalidate references before spending model requests.
        for task in tasks.TASKS:
            result = evaluate(args, task, 'verus', tasks.reference(task, 'verus'), tasks.cases(task, True),
                              args.out/f"reference-{task['id']}")
            if not result['accepted']:
                raise RuntimeError('reference preflight failed')
        results = []
        for rep in range(2):
            for task in tasks.TASKS:
                result = trial(args, task, rep)
                results.append(result)
                write(args.out/'progress.json', results)
                print(task['id'], rep, result['status'], result['success'], flush=True)
        write(args.out/'summary.json', dict(trials=results))


if __name__ == '__main__':
    main()
