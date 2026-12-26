#!/usr/bin/env python3
"""Fixed stateful Rust/Verus context ablation; preserve complete verifier input."""
import argparse
import fcntl
import json
from pathlib import Path
import re
import time

import application_calibration as app
from application_changes import body_span, sha

TASK_IDS = ('reservation-accounting', 'iterative-chains')
CONDITIONS = ('rust-full', 'verus-full', 'rust-interface', 'verus-interface')
ORIGINAL_PROMPT = app.prompt_for
CORPUS = app.corpus()
PUBLIC = app.PUBLIC + CORPUS[:32]
HIDDEN = CORPUS[32:]


def interface(code, editable, arm):
    """Presentation only. Keep all specifications and contracts unchanged."""
    spans = []
    for name in re.findall(r'^pub fn (\w+)\(', code, re.M):
        if name not in editable:
            spans.append(body_span(code, name, arm))
    if arm == 'verus':
        for match in re.finditer(r'^proof fn \w+\(', code, re.M):
            opening = code.index('\n{\n', match.end()) + 1
            closing = re.search(r'^}', code[opening+1:], re.M)
            if closing is None:
                raise ValueError('missing proof helper closing brace')
            spans.append((opening+1, opening+1+closing.start()))
    for start, end in sorted(spans, reverse=True):
        code = code[:start] + '\n    /* implementation omitted from context; checked in full */\n' + code[end:]
    return code


def prompt_for(task, arm, programs, feedback, history, attempt, mode):
    payload = json.loads(ORIGINAL_PROMPT(task, arm, programs, feedback, history, attempt))
    payload['public_traces'] = PUBLIC
    if mode == 'interface':
        payload['source'] = {name: interface(code, [t.split('::')[1] for t in task['allowed']
                                                  if t.startswith(name+'::')], arm)
                             for name, code in programs.items()}
        payload['dependency_accounts'] = interface(payload['dependency_accounts'], [], arm)
        payload['context_policy'] = ('Noneditable implementation bodies omitted for context only. '
            'All original code is verified/compiled together after edits. '
            'Contracts and specification definitions remain authoritative; omitted bodies are not editable.')
    return json.dumps(payload)


def schedule():
    result = []
    for rep in range(2):
        for i, task in enumerate(TASK_IDS):
            n = (i+rep) % len(CONDITIONS)
            for condition in CONDITIONS[n:]+CONDITIONS[:n]:
                result.append(dict(task=task, condition=condition, repetition=rep))
    return result


def main():
    if not __debug__:
        raise RuntimeError('Assertions required')
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--opencode', default='/home/razze/.opencode/bin/opencode')
    parser.add_argument('--trials', action='store_true')
    parser.add_argument('--resume', action='store_true')
    args = parser.parse_args()
    root = args.out.resolve()
    root.mkdir(parents=True, exist_ok=args.resume)
    with (root/'.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if not args.resume:
            started = time.monotonic()
            inputs = list(dict.fromkeys(app.INPUTS + ['scripts/assurance_routing.py',
                         'benchmarks/assurance-routing-v1/PROTOCOL.md']))
            hashes = {}
            for name in inputs:
                text = Path(name).read_text()
                hashes[name] = sha(text)
                target = root/'inputs'/name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(text)
            app.write(root/'manifest.json', dict(files=hashes, schedule=schedule(), model=app.MODEL,
                unsupported=[dict(task=t, arm='proof-lang', reason='collections/loops/state unsupported') for t in TASK_IDS]))
            app.write(root/'public.json', PUBLIC)
            app.write(root/'hidden.json', HIDDEN)
            args.out = root/'preflight'
            args.out.mkdir()
            app.preflight(args)
            app.write(root/'setup.json', dict(preflight_seconds=time.monotonic()-started,
                authoring_effort='not metered; retained prototype source is not free setup',
                historical_toolchain_effort=None))
        manifest = json.loads((root/'manifest.json').read_text())
        assert manifest['schedule'] == schedule()
        assert all(sha(Path(p).read_text()) == h for p, h in manifest['files'].items())
        assert (root/'setup.json').exists(), 'preflight incomplete'
        if not args.trials:
            return
        app.PUBLIC = PUBLIC
        app.corpus = lambda: HIDDEN
        results = []
        for entry in schedule():
            arm, mode = entry['condition'].split('-')
            args.out = root/entry['condition']
            args.out.mkdir(exist_ok=True)
            app.prompt_for = lambda *a: prompt_for(*a, mode=mode)
            record = app.trial(args, dict(task=entry['task'], arm=arm, repetition=entry['repetition']))
            results.append(dict(record, condition=entry['condition']))
            app.write(root/'progress.json', results)
            print(entry, record['status'], record.get('success'), flush=True)
        app.write(root/'summary.json', dict(trials=results, unsupported=manifest['unsupported']))


if __name__ == '__main__':
    main()
