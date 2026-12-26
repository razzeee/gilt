#!/usr/bin/env python3
"""Audit generated facts and stored verifier/runtime results of the frame screen."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys


def load(path):
    return json.loads(path.read_text())


def grade(directory, expected=None):
    build = load(directory/'build.json')
    text = build['stdout']+build['stderr']
    if build['exit']:
        return False
    candidate = directory/'candidate.rs'
    if candidate.exists() and 'verus!' in candidate.read_text():
        assert re.search(r'verification results:: \d+ verified, 0 errors', text)
    if expected is None:
        return True
    execution = load(directory/'execution.json')
    actual = [json.loads(line) for line in execution['stdout'].splitlines()]
    return execution['exit'] == 0 and actual == expected


def audit(root):
    if not __debug__:
        raise RuntimeError('Assertions required')
    manifest = load(root/'manifest.json')
    for name, value in manifest['sources'].items():
        assert hashlib.sha256((root/'inputs'/name).read_bytes()).hexdigest() == value
    # Frozen task rendering and inference only; no external calls during audit.
    sys.path.insert(0, str(root/'inputs/scripts'))
    import frame_tasks as tasks
    import frame_assist as assist
    from application_changes import body_of, replace_body
    for module in (tasks, assist):
        assert Path(module.__file__).resolve().is_relative_to(root/'inputs/scripts')
    corpus = load(root/'corpus.json')
    new_helped = []
    for task in tasks.TASKS:
        assert corpus[task['id']] == json.loads(json.dumps(dict(public=tasks.cases(task), hidden=tasks.cases(task, True))))
        expected = [tasks.oracle(task, case) for case in corpus[task['id']]['hidden']]
        for arm in ('rust', 'verus'):
            for kind, body, accepted in [('reference', tasks.reference(task, arm), True), ('seed', 'values', False)]:
                directory = root/f"{kind}-{task['id']}-{arm}"
                assert (directory/'candidate.rs').read_text() == tasks.source(task, arm, body)
                assert grade(directory, expected) == accepted
        missing = tasks.reference(task, 'verus', frame=False)
        directory = root/f"missing-{task['id']}"
        assert (directory/'candidate.rs').read_text() == tasks.source(task, 'verus', missing)
        before = grade(directory, expected)
        directory = root/f"assisted-{task['id']}"
        assert (directory/'candidate.rs').read_text() == tasks.source(task, 'verus', assist.propose(missing))
        assert grade(directory, expected)
        new_helped.append(not before)
    task = tasks.TASKS[0]
    baseline = tasks.reference(task, 'verus').replace('let mut i: usize', 'let ghost mutable_snapshot = model(out);\n    let mut i: usize')
    assert (root/'negative-baseline/candidate.rs').read_text() == tasks.source(task, 'verus', baseline)
    assert grade(root/'negative-baseline', [tasks.oracle(task, c) for c in tasks.cases(task, True)])
    assert (root/'negative-generated/candidate.rs').read_text() == tasks.source(task, 'verus', assist.propose(baseline))
    result = load(root/'negative-generated/build.json')
    assert result['exit'] and re.search(r'verification results:: \d+ verified, [1-9]\d* errors', result['stdout']+result['stderr'])
    controls = load(root/'known-controls.json')
    assert {(r['condition'], r['repetition']) for r in controls} == {(c, r) for c in ('verus-full', 'verus-interface') for r in range(2)}
    assert len(controls) == 4
    for row in controls:
        path = root/f"known-{row['condition']}-{row['repetition']}"
        code = (path/'baseline/source.rs').read_text()
        generated = assist.propose(body_of(code, 'process_from', 'verus'))
        assert (path/'assisted/source.rs').read_text() == replace_body(code, 'process_from', generated, 'verus')
        for name in ('pending.rs', 'accounts.rs'):
            assert (path/'baseline'/name).read_bytes() == (path/'assisted'/name).read_bytes()
        failed = load(path/'baseline/build.json')
        passed = load(path/'assisted/build.json')
        assert failed['exit'] and re.search(r'verification results:: \d+ verified, [1-9]\d* errors', failed['stdout']+failed['stderr'])
        assert passed['exit'] == 0 and re.search(r'verification results:: \d+ verified, 0 errors', passed['stdout']+passed['stderr'])
        assert row['assisted']['accepted'] and row['assisted']['snapshots'] == 1288
        execution = load(path/'assisted/execution.json')
        assert execution['exit'] == 0 and len(execution['stdout'].splitlines()) == 1288
    return dict(audit='passed', known_failures_repaired=4, new_tasks_helped=sum(new_helped),
                new_tasks=3, invalid_fact_rejected=True, new_model_trials=0,
                decision='mechanism works on known failures; generalization not established; do not launch an efficacy trial on these ceiling fixtures')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('directory', type=Path)
    args = parser.parse_args()
    root = args.directory.resolve()
    result = audit(root)
    (root/'audit.json').write_text(json.dumps(result, indent=2)+'\n')
    print(json.dumps(result, indent=2))
