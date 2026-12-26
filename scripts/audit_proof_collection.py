#!/usr/bin/env python3
"""Reconstruct fresh proposals, automatic retries, grades and usage."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys


def load(path):
    return json.loads(path.read_text())


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def audit(root):
    if not __debug__:
        raise RuntimeError('Assertions required')
    manifest = load(root/'manifest.json')
    for name, expected in manifest['sources'].items():
        assert sha((root/'inputs'/name).read_text()) == expected
    sys.path.insert(0, str(root/'inputs/scripts'))
    import frame_tasks as tasks
    from frame_assist import propose
    from calibration import checked_body
    from model_transport import sum_usage
    assert Path(tasks.__file__).resolve().is_relative_to(root/'inputs/scripts')

    def grade(directory, task, body, hidden=False):
        assert (directory/'candidate.rs').read_text() == tasks.source(task, 'verus', body)
        build = load(directory/'build.json')
        text = build['stdout']+build['stderr']
        if build['exit']:
            return False, 'proof-failure' if re.search(r'verification results:: \d+ verified, [1-9]\d* errors', text) else 'compiler-or-infrastructure-failure'
        assert re.search(r'verification results:: \d+ verified, 0 errors', text)
        run = load(directory/'execution.json')
        actual = [json.loads(line) for line in run['stdout'].splitlines()]
        accepted = run['exit'] == 0 and actual == [tasks.oracle(task,c) for c in tasks.cases(task, hidden)]
        return accepted, 'accepted' if accepted else 'behavior-failure'

    for task in tasks.TASKS:
        assert grade(root/f"reference-{task['id']}", task, tasks.reference(task, 'verus'), True)[0]
    summary = load(root/'summary.json')
    assert len(summary['trials']) == len(manifest['schedule']) == 6
    assert manifest['schedule'] == [dict(task=t['id'], repetition=r) for r in range(2) for t in tasks.TASKS]
    sessions, counts, rows = set(), {}, []
    for entry, trial in zip(manifest['schedule'], summary['trials']):
        assert all(trial[k] == v for k,v in entry.items())
        directory = root/f"{entry['repetition']}-{entry['task']}"
        assert load(directory/'trial.json') == trial
        task = next(t for t in tasks.TASKS if t['id'] == entry['task'])
        body, history = 'values', []
        initial, _ = grade(directory/'initial', task, body)
        for i, attempt in enumerate(trial['attempts']):
            prompt_text = (directory/f'{i}.prompt.json').read_text()
            prompt = json.loads(prompt_text)
            response = load(directory/f'{i}.response.json')
            assert sha(prompt_text) == attempt['prompt_sha256']
            assert sha(response['text']) == attempt['response_sha256']
            assert prompt['source'] == tasks.source(task, 'verus', body)
            assert prompt['requirement'] == task['requirement'] and prompt['history'] == history
            if i:
                assert prompt['feedback'] == trial['attempts'][i-1]['feedback']
            else:
                assert prompt['feedback']['accepted'] == initial
            assert response['session_id'] not in sessions and response['model'] == manifest['model']
            sessions.add(response['session_id'])
            metadata = load(directory/f'{i}.transport.json')
            assert metadata['session_id'] == response['session_id']
            assert metadata['usage_complete'] and metadata['known_usage'] == response['usage'] == attempt['usage']
            try:
                parsed = json.loads(response['text'])
                if not isinstance(parsed,dict) or set(parsed) != {'body'}:
                    raise ValueError('bad proposal')
                body = checked_body(parsed['body'], 'verus')
            except (ValueError, TypeError):
                assert attempt['kind'] == 'proposal-error'
            else:
                accepted, kind = grade(directory/f'{i}-original', task, body)
                assert accepted == attempt['original']['accepted'] and kind == attempt['kind']
                generated = propose(body) if not accepted else None
                assert (attempt['automatic'] is not None) == (generated is not None)
                if generated is not None:
                    automatic, _ = grade(directory/f'{i}-automatic', task, generated)
                    assert automatic == attempt['automatic']['accepted']
                    if automatic:
                        body, accepted = generated, True
                assert attempt['feedback']['accepted'] == (accepted and bool(re.search(r'\bwhile\b', body)))
            counts[attempt['kind']] = counts.get(attempt['kind'], 0)+1
            history.append(dict(response=response['text'], feedback=attempt['feedback']))
        if trial['status'] == 'completed':
            accepted, _ = grade(directory/'hidden', task, body, True)
            assert trial['success'] == (accepted and bool(re.search(r'\bwhile\b', body)))
        captures = [load(p) for p in directory.glob('*.transport.json')]
        known = sum_usage([dict(usage=c['known_usage']) for c in captures])
        assert known == trial['known_usage']
        complete = bool(captures) and all(c['usage_complete'] for c in captures)
        assert trial['usage_complete'] == complete and trial['usage'] == (known if complete else None)
        rows.append(trial)
    automatic = [a['automatic'] for r in rows for a in r['attempts'] if a['automatic'] is not None]
    return dict(audit='passed', trials=len(rows), successes=sum(r['success'] for r in rows),
                all_completed=all(r['status']=='completed' for r in rows),
                usage_complete=all(r['usage_complete'] for r in rows),
                known_usage=sum_usage([dict(usage=r['known_usage']) for r in rows]),
                original_attempt_kinds=counts, automatic_attempts=len(automatic),
                automatic_repairs=sum(a['accepted'] for a in automatic),
                automatic_ms=sum(a['elapsed_ms'] for a in automatic), sessions=len(sessions),
                first_pass_trials=sum(len(r['attempts'])==1 and r['attempts'][0]['kind']=='accepted' for r in rows),
                note='Six fresh trials on three related tasks. All outcomes retained; no paired cost counterfactual.')


if __name__ == '__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('directory',type=Path)
    args=parser.parse_args()
    root=args.directory.resolve()
    result=audit(root)
    (root/'audit.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps(result,indent=2))
