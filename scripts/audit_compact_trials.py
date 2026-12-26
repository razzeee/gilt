#!/usr/bin/env python3
"""Reconstruct frozen compact trials and apply the predeclared narrow gates."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import statistics
import sys


def load(path):
    return json.loads(path.read_text())


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def grade(directory, arm, expected):
    if arm == 'proof':
        verification = load(directory/'verification.json')
        if verification['status'] != 'passed':
            return False
    else:
        build = load(directory/'build.json')
        if build['exit']:
            return False
        if arm == 'verus':
            assert re.search(r'verification results:: \d+ verified, 0 errors', build['stdout']+build['stderr'])
    execution = load(directory/'execution.json')
    try:
        actual = [json.loads(line) for line in execution['stdout'].splitlines()]
    except ValueError:
        actual = []
    return execution['exit'] == 0 and actual == expected


def audit(root):
    if not __debug__:
        raise RuntimeError('Run audit with Python assertions enabled')
    root = root.resolve()
    manifest = load(root/'manifest.json')
    for name, expected in manifest['sources'].items():
        assert digest((root/'inputs'/name).read_text()) == expected, name
    preflight_root = Path(manifest['preflight']).resolve()
    assert digest((preflight_root/'summary.json').read_text()) == manifest['preflight_summary_sha256']
    sys.path.insert(0, str(root/'inputs/scripts'))
    os.chdir(root/'inputs')
    import compact_tasks as tasks
    import compact_trials as runner
    import calibration
    from calibration_tasks import source
    from model_transport import sum_usage
    for module in (tasks, runner, calibration):
        assert Path(module.__file__).resolve().is_relative_to(root/'inputs/scripts')
    assert manifest['schedule'] == runner.schedule() and manifest['model'] == runner.MODEL
    corpus = load(root/'corpus.json')
    expected_preflight = {(t['id'], a, k) for t in tasks.TASKS for a in ('proof', 'rust', 'verus')
                          for k in ('reference', 'seed')}
    preflight = load(preflight_root/'summary.json')
    assert preflight['passed'] and len(preflight['results']) == len(expected_preflight)
    assert {(r['task'], r['arm'], r['kind']) for r in preflight['results']} == expected_preflight
    for task in tasks.TASKS:
        assert corpus[task['id']] == json.loads(json.dumps(dict(public=tasks.cases(task), hidden=tasks.cases(task, hidden=True))))
        hidden = [tasks.oracle(task, c) for c in corpus[task['id']]['hidden']]
        for arm in ('proof', 'rust', 'verus'):
            suffix = 'proof' if arm == 'proof' else 'rs'
            for kind in ('reference', 'seed'):
                directory = preflight_root/f"{task['id']}-{arm}-{kind}"
                assert (directory/f'candidate.{suffix}').read_text() == source(task, arm, task[kind])
                assert grade(directory, arm, hidden) == (kind == 'reference')
    summary = load(root/'summary.json')
    assert summary['model'] == manifest['model']
    assert summary['unsupported'] == manifest['unsupported'] == tasks.UNSUPPORTED
    assert len(summary['trials']) == 24
    rows, sessions = [], set()
    for entry, trial in zip(manifest['schedule'], summary['trials']):
        assert all(trial[k] == v for k, v in entry.items())
        task = next(t for t in tasks.TASKS if t['id'] == entry['task'])
        arm = entry['arm']
        directory = root/f"trial-{entry['repetition']}-{entry['task']}-{arm}"
        assert trial == load(directory/'trial.json')
        suffix = 'proof' if arm == 'proof' else 'rs'
        body = task['seed']
        responses = sorted(directory.glob('attempt-*.response.json'),
                           key=lambda p: int(p.name.split('-')[1].split('.')[0]))
        for path in responses:
            index = int(path.name.split('-')[1].split('.')[0])
            response = load(path)
            prompt_text = (directory/f'attempt-{index}.prompt.json').read_text()
            prompt = json.loads(prompt_text)
            assert prompt['source'] == source(task, arm, body)
            assert prompt['arm'] == arm and prompt['requirement'] == task['requirement']
            assert response['model'] == manifest['model']
            assert response['session_id'] not in sessions
            sessions.add(response['session_id'])
            metadata = load(directory/f'attempt-{index}.transport.json')
            assert metadata['session_id'] == response['session_id']
            assert metadata['usage_complete'] and metadata['known_usage'] == response['usage']
            if index < len(trial['attempts']):
                attempt = trial['attempts'][index]
                assert attempt['usage'] == response['usage']
                assert attempt['prompt_sha256'] == digest(prompt_text)
                assert attempt['response_sha256'] == digest(response['text'])
                assert attempt['prompt_bytes'] == len(prompt_text.encode())
            try:
                parsed = json.loads(response['text'])
                if not isinstance(parsed, dict) or set(parsed) != {'body'}:
                    raise ValueError('invalid proposal')
                candidate = calibration.checked_body(parsed['body'], arm)
            except (ValueError, TypeError):
                continue
            body = candidate
            candidate_directory = directory/f'attempt-{index}'
            if (candidate_directory/f'candidate.{suffix}').exists():
                assert (candidate_directory/f'candidate.{suffix}').read_text() == source(task, arm, body)
                if index < len(trial['attempts']):
                    expected = [tasks.oracle(task, c) for c in corpus[task['id']]['public']]
                    assert grade(candidate_directory, arm, expected) == trial['attempts'][index]['feedback']['accepted']
        captures = [load(p) for p in directory.glob('attempt-*.transport.json')]
        known = sum_usage([{'usage': c['known_usage']} for c in captures])
        assert trial['known_usage'] == known
        if trial['usage_complete']:
            assert captures and all(c['usage_complete'] for c in captures) and trial['usage'] == known
        else:
            assert trial['usage'] is None
        if trial['status'] == 'completed':
            assert len(responses) == len(trial['attempts'])
            assert (directory/'hidden'/f'candidate.{suffix}').read_text() == source(task, arm, body)
            expected = [tasks.oracle(task, c) for c in corpus[task['id']]['hidden']]
            accepted = grade(directory/'hidden', arm, expected)
            assert trial['success'] == trial['hidden']['accepted'] == accepted
            assert trial['final_body_bytes'] == len(body.encode())
            assert trial['final_source_bytes'] == len(source(task, arm, body).encode())
        rows.append(dict(task=task['id'], arm=arm, repetition=entry['repetition'],
                         status=trial['status'], success=trial['success'], proposals=len(responses),
                         usage=trial['usage'], known_usage=known, usage_complete=trial['usage_complete'],
                         elapsed_ms=trial.get('elapsed_ms'), final_body_bytes=trial.get('final_body_bytes'),
                         final_source_bytes=trial.get('final_source_bytes'),
                         model_ms=sum(a['model_ms'] for a in trial['attempts']),
                         visible_grading_ms=sum(a['feedback'].get('elapsed_ms', 0) for a in trial['attempts']),
                         hidden_grading_ms=trial.get('hidden', {}).get('elapsed_ms')))
    complete = all(r['status'] == 'completed' and r['usage_complete'] for r in rows)
    totals = {}
    for arm in ('proof', 'rust', 'verus'):
        selected = [r for r in rows if r['arm'] == arm]
        measured = all(r['usage_complete'] for r in selected)
        totals[arm] = dict(successes=sum(r['success'] for r in selected), trials=len(selected),
                           proposals=sum(r['proposals'] for r in selected),
                           usage=sum_usage(selected) if measured else None,
                           known_usage=sum_usage([{'usage': r['known_usage']} for r in selected]),
                           median_ms=statistics.median(r['elapsed_ms'] for r in selected) if complete else None,
                           median_body_bytes=statistics.median(r['final_body_bytes'] for r in selected) if complete else None,
                           median_source_bytes=statistics.median(r['final_source_bytes'] for r in selected) if complete else None,
                           model_ms=sum(r['model_ms'] for r in selected),
                           visible_grading_ms=sum(r['visible_grading_ms'] for r in selected))
    groups = []
    for task in tasks.TASKS:
        groups.append(dict(task=task['id'], arms={a: dict(
            successes=sum(r['success'] for r in rows if r['task'] == task['id'] and r['arm'] == a),
            input=sum(r['known_usage']['input'] for r in rows if r['task'] == task['id'] and r['arm'] == a),
            output=sum(r['known_usage']['output'] for r in rows if r['task'] == task['id'] and r['arm'] == a))
            for a in totals}))
    gates = {}
    if complete:
        proof = totals['proof']
        gates['success'] = proof['successes'] >= 0.9*proof['trials'] and all(proof['successes'] >= totals[a]['successes'] for a in ('rust', 'verus'))
        for arm in ('rust', 'verus'):
            other = totals[arm]
            gates[f'input_vs_{arm}'] = proof['usage']['input'] <= 0.8*other['usage']['input']
            gates[f'output_vs_{arm}'] = proof['usage']['output'] <= other['usage']['output']
            gates[f'latency_vs_{arm}'] = proof['median_ms'] <= 1.1*other['median_ms']
            favorable = sum(sum(r['usage']['input'] for r in rows if r['task'] == t['id'] and r['arm'] == 'proof')
                            < sum(r['usage']['input'] for r in rows if r['task'] == t['id'] and r['arm'] == arm)
                            for t in tasks.TASKS)
            gates[f'task_direction_vs_{arm}'] = favorable >= 3
    decision = 'inconclusive-incomplete-measurements' if not complete else ('continue-narrow-test' if all(gates.values()) else 'stop-compact-scalar-productivity-bet')
    return dict(audit='passed', decision=decision, gates=gates, totals=totals, trials=rows, task_groups=groups,
                all_first_proposal=all(r['success'] and r['proposals'] == 1 for r in rows),
                usage_coverage=sum(r['usage_complete'] for r in rows)/len(rows),
                unique_response_sessions=len(sessions),
                limitations=['four same-system scalar tasks, not an independent effectiveness study',
                             'components separate; no combined billed-token metric',
                             'unsupported anchors retained; no general application support claim'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('directory', type=Path)
    parser.add_argument('--write', action='store_true')
    args = parser.parse_args()
    root = args.directory.resolve()
    result = audit(root)
    if args.write:
        (root/'audit.json').write_text(json.dumps(result, indent=2)+'\n')
    print(json.dumps({k: v for k, v in result.items() if k != 'trials'}, indent=2))
